//! Synchronous WinHTTP transport. It only runs on a background worker. URLs
//! come from the provider client, never from user-supplied app configuration.
use crate::platform::wide;
use daymark_calendar::sync::{MAX_PAGE, Problem, Provider, Request, Response, Result, Transport};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;
use zeroize::Zeroizing;

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            Err(Problem::Network)
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: only non-null owned handles are constructed. Each closes once.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn ok(value: i32) -> Result<()> {
    if value == 0 {
        Err(Problem::Network)
    } else {
        Ok(())
    }
}

pub struct Web {
    session: Handle,
    stop: Arc<AtomicBool>,
    deadline: Instant,
}

impl Web {
    pub fn new(stop: Arc<AtomicBool>) -> Result<Self> {
        // SAFETY: the user agent is a nul-terminated, static wide string.
        let session = Handle::new(unsafe {
            WinHttpOpen(
                windows_sys::w!("Daymark/0.16"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        })?;
        // SAFETY: the session remains live for all requests.
        ok(unsafe { WinHttpSetTimeouts(session.0, 10_000, 15_000, 15_000, 25_000) })?;
        Ok(Self {
            session,
            stop,
            deadline: Instant::now() + Duration::from_secs(360),
        })
    }
    fn read(
        &self,
        request: &Handle,
        limit: usize,
        finish_exchange: bool,
    ) -> Result<Zeroizing<Vec<u8>>> {
        let mut body = Zeroizing::new(vec![]);
        let mut buffer = Zeroizing::new([0_u8; 32 * 1024]);
        loop {
            // An already-sent token request may rotate a refresh token.
            // Finish this one bounded response so a cancelled download
            // doesn't lose the only valid sign-in. No new request follows.
            if finish_exchange {
                if Instant::now() >= self.deadline {
                    return Err(Problem::Timeout);
                }
            } else {
                self.check()?;
            }
            let mut read = 0;
            // SAFETY: the read is synchronous. Both output buffers are live and sized.
            ok(unsafe {
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut read,
                )
            })?;
            if read == 0 {
                break;
            }
            if body.len().saturating_add(read as usize) > limit {
                return Err(Problem::Limit);
            }
            body.extend_from_slice(&buffer[..read as usize]);
        }
        Ok(body)
    }
}
impl Transport for Web {
    fn check(&self) -> Result<()> {
        if self.stop.load(Ordering::Acquire) {
            Err(Problem::Cancelled)
        } else if Instant::now() >= self.deadline {
            Err(Problem::Timeout)
        } else {
            Ok(())
        }
    }
    fn send(&self, request: Request<'_>) -> Result<Response> {
        self.check()?;
        let (url,verb,headers,data,limit)=match request {
            Request::Token{provider,form}=>(provider.token_url(),"POST", Zeroizing::new("Content-Type: application/x-www-form-urlencoded\r\nAccept: application/json\r\n".to_owned()),form.as_bytes(),256*1024),
            Request::Read{provider,url,bearer}=>{
                let expected=if provider==Provider::Google{"https://www.googleapis.com/calendar/v3/"}else{"https://graph.microsoft.com/v1.0/me/"};
                if !url.starts_with(expected)||bearer.is_empty() ||!bearer.bytes().all(|b|b.is_ascii_graphic()){
                    return Err(Problem::InvalidPage)
                }
                let extra=if provider==Provider::Microsoft {"Prefer: IdType=\"ImmutableId\", outlook.timezone=\"UTC\"\r\n"}else{""};
                (url,"GET",Zeroizing::new(format!("Authorization: Bearer {bearer}\r\nAccept: application/json\r\n{extra}")), &[][..],MAX_PAGE)
            }
        };
        let target = url.parse::<http::Uri>().map_err(|_| Problem::InvalidPage)?;
        let host = wide(target.host().ok_or(Problem::InvalidPage)?);
        let path = wide(
            target
                .path_and_query()
                .ok_or(Problem::InvalidPage)?
                .as_str(),
        );
        let method = wide(verb);
        let headers = Zeroizing::new(wide(&headers));
        let len = u32::try_from(data.len()).map_err(|_| Problem::Limit)?;
        // SAFETY: session, connection, request and all wide strings outlive these
        // synchronous calls. TLS validation uses Windows defaults. No credentials,
        // cookies, or redirects are implicitly followed.
        unsafe {
            let connection = Handle::new(WinHttpConnect(self.session.0, host.as_ptr(), 443, 0))?;
            let req = Handle::new(WinHttpOpenRequest(
                connection.0,
                method.as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE,
            ))?;
            let flags = WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_AUTHENTICATION;
            ok(WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&raw const flags).cast(),
                size_of::<u32>() as u32,
            ))?;
            ok(WinHttpSendRequest(
                req.0,
                headers.as_ptr(),
                (headers.len() - 1) as u32,
                if len == 0 {
                    null()
                } else {
                    data.as_ptr().cast()
                },
                len,
                len,
                0,
            ))?;
            ok(WinHttpReceiveResponse(req.0, null_mut()))?;
            let mut status = 0u32;
            let mut bytes = size_of::<u32>() as u32;
            ok(WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&raw mut status).cast(),
                &mut bytes,
                null_mut(),
            ))?;
            let mut wait = [0u16; 128];
            bytes = size_of_val(&wait) as u32;
            let retry_after = (WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_RETRY_AFTER,
                null(),
                wait.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            ) != 0)
                .then(|| String::from_utf16_lossy(&wait[..bytes as usize / 2]));
            let body = match status {
                200 => self.read(&req, limit, verb == "POST")?,
                400 | 401 if verb == "POST" => self.read(&req, limit, false)?,
                403 if verb == "GET" => self.read(&req, 256 * 1024, false)?,
                _ => Zeroizing::new(vec![]),
            };
            Ok(Response {
                status: status as u16,
                body,
                retry_after,
            })
        }
    }
}
