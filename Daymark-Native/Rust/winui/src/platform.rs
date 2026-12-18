use daymark_calendar::sync::{Problem, Result};
use std::{
    ffi::{OsString, c_void},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HWND, LocalFree},
    Security::Cryptography::*,
    UI::{
        Controls::Dialogs::*,
        Shell::ShellExecuteW,
        WindowsAndMessaging::{MB_ICONERROR, MessageBoxW, SW_SHOWNORMAL},
    },
};
use zeroize::{Zeroize, Zeroizing};

pub mod refresh;

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn report_error(message: &str) {
    // SAFETY: both strings are valid for the synchronous dialog.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            windows_sys::w!("Daymark"),
            MB_ICONERROR,
        );
    }
}

pub fn browser(url: &str) -> Result<()> {
    if ![
        "https://accounts.google.com/o/oauth2/v2/auth?",
        "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?",
        "https://console.cloud.google.com/",
        "https://entra.microsoft.com/",
        "https://developers.google.com/identity/protocols/oauth2/native-app",
        "https://learn.microsoft.com/en-us/entra/identity-platform/",
    ]
    .iter()
    .any(|base| url.starts_with(base))
        || url.contains(['\0', '\r', '\n'])
    {
        return Err(Problem::Browser);
    }
    open_https(url)
}

pub fn meeting(
    links: &daymark_calendar::sync::EventLinks,
    kind: daymark_calendar::sync::Destination,
) -> Result<()> {
    open_https(links.url(kind).ok_or(Problem::Browser)?)
}

fn open_https(url: &str) -> Result<()> {
    // SAFETY: allowlisted HTTPS URIs open as documents, without any shell arguments.
    let value = unsafe {
        ShellExecuteW(
            null_mut(),
            windows_sys::w!("open"),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if value as isize > 32 {
        Ok(())
    } else {
        Err(Problem::Browser)
    }
}

/// Windows DPAPI with current-user scope. The returned native buffer is
/// zeroed before LocalFree, including when decrypting an account cache.
pub fn protect(bytes: &[u8], encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| Problem::Limit)?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI borrows the input and allocates the result. No prompt or
    // machine-wide protection flag is used. Output is released exactly once.
    unsafe {
        let success = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if success == 0 || output.pbData.is_null() {
            return Err(Problem::Storage);
        }
        let value = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = Zeroizing::new(value.to_vec());
        value.zeroize();
        LocalFree(output.pbData as *mut c_void);
        Ok(copy)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Report,
    Google,
    ReadBackup,
    SaveBackup,
    ReadProfile,
    SaveProfile,
    ReadIcs,
    SaveIcs,
}
pub fn file_dialog(kind: FileKind, hwnd: HWND) -> Option<PathBuf> {
    let report = kind == FileKind::Report;
    let save = matches!(
        kind,
        FileKind::Report | FileKind::SaveBackup | FileKind::SaveProfile | FileKind::SaveIcs
    );
    let ics = matches!(kind, FileKind::ReadIcs | FileKind::SaveIcs);
    let profile = matches!(kind, FileKind::ReadProfile | FileKind::SaveProfile);
    let title = wide(match kind {
        FileKind::Report => "Save Daymark diagnostics",
        FileKind::ReadProfile => "Review Daymark local profile",
        FileKind::SaveProfile => "Save Daymark local profile",
        FileKind::Google => "Choose a Google desktop client JSON",
        FileKind::ReadBackup => "Open a Daymark backup",
        FileKind::SaveBackup => "Save local calendar backup",
        FileKind::ReadIcs => "Import calendar events",
        FileKind::SaveIcs => "Export local calendar events",
    });
    let filter = wide(if report {
        "Text files\0*.txt\0"
    } else if ics {
        "iCalendar files\0*.ics\0"
    } else {
        "JSON files\0*.json\0"
    });
    let ext = wide(if report {
        "txt"
    } else if ics {
        "ics"
    } else {
        "json"
    });
    let mut filename = vec![0u16; 32_768];
    if save {
        let name = wide(if report {
            "Daymark-diagnostics.txt"
        } else if ics {
            "Daymark-events.ics"
        } else if profile {
            "Daymark-profile.json"
        } else {
            "Daymark-backup.json"
        });
        filename[..name.len()].copy_from_slice(&name);
    }
    let mut picker = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        lpstrDefExt: ext.as_ptr(),
        lpstrFile: filename.as_mut_ptr(),
        nMaxFile: filename.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // SAFETY: the buffers remain live throughout this modal, synchronous call.
    let success = unsafe {
        if save {
            GetSaveFileNameW(&mut picker)
        } else {
            GetOpenFileNameW(&mut picker)
        }
    };
    if success == 0 {
        return None;
    }
    let end = filename.iter().position(|&c| c == 0)?;
    Some(Path::new(&OsString::from_wide(&filename[..end])).to_owned())
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct Bounds {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    maximized: bool,
}
impl From<windows_reactor::WindowPlacement> for Bounds {
    fn from(place: windows_reactor::WindowPlacement) -> Self {
        Self {
            left: place.x,
            top: place.y,
            width: place.width,
            height: place.height,
            maximized: place.maximized,
        }
    }
}
impl Bounds {
    pub fn preview(&self, compact: bool) -> windows_reactor::WindowPlacement {
        let mut place = self.placement();
        if compact {
            // SAFETY: get the current system scale without changing DPI awareness.
            let scale =
                unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem().max(96) } as f64 / 96.;
            place.width = (740. * scale).round() as i32;
            place.height = (512. * scale).round() as i32;
            place.maximized = false;
        }
        place
    }
    pub fn placement(self) -> windows_reactor::WindowPlacement {
        use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::HiDpi::GetDpiForSystem};
        let saved = (240..=32768).contains(&self.width)
            && (200..=32768).contains(&self.height)
            && self.left.abs_diff(0) <= 131072
            && self.top.abs_diff(0) <= 131072;
        let preferred = if saved {
            RECT {
                left: self.left,
                top: self.top,
                right: self.left + self.width,
                bottom: self.top + self.height,
            }
        } else {
            RECT::default()
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: both rectangles are initialized. Use the target display's
        // working area so the caption buttons are always on screen.
        let scale = unsafe {
            let monitor = MonitorFromRect(&preferred, MONITOR_DEFAULTTOPRIMARY);
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                info.rcWork = RECT {
                    left: 0,
                    top: 0,
                    right: 1240,
                    bottom: 780,
                };
            }
            GetDpiForSystem().max(96) as f64 / 96.
        };
        let area = info.rcWork;
        let width = (area.right - area.left).max(1);
        let height = (area.bottom - area.top).max(1);
        let dimensions = |size: i32, min: f64, max: f64, previous: i32| {
            if saved {
                previous
            } else {
                size - (64. * scale) as i32
            }
            .clamp(
                ((min * scale) as i32).min(size),
                if saved {
                    size
                } else {
                    size.min((max * scale) as i32)
                },
            )
        };
        let w = dimensions(width, 740., 1440., self.width);
        let h = dimensions(height, 500., 928., self.height);
        let keep = saved
            && self.left + w > area.left
            && self.top + h > area.top
            && self.left < area.right
            && self.top < area.bottom;
        windows_reactor::WindowPlacement {
            width: w,
            height: h,
            maximized: saved && self.maximized,
            x: if keep {
                self.left.clamp(area.left, area.right - w)
            } else {
                area.left + (width - w) / 2
            },
            y: if keep {
                self.top.clamp(area.top, area.bottom - h)
            } else {
                area.top + (height - h) / 2
            },
        }
    }
}
