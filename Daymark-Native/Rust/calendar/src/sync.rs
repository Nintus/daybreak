//! Read-only, provider-expanded calendar snapshots. The host commits a complete
//! account in one step. No transport operation here can edit a remote calendar.
use crate::model::{Calendar, Event};
use crate::zone;
use chrono::{DateTime, Months, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use http::Uri;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    time::{Duration, SystemTime},
};
use uuid::Uuid;
use zeroize::Zeroizing;

mod activity;
mod pages;
pub use activity::{Changes, Failure, INTERVAL_MINUTES, refresh_due};
mod links;
pub use links::{Destination, EventLinks};
pub use pages::{SyncPlan, discover, refresh_checked, snapshot, snapshot_checked};
pub const MAX_PAGE: usize = 20 * 1024 * 1024;
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_SELECTED: usize = 50;
pub const MAX_EVENTS: usize = 50_000;
pub type Result<T> = std::result::Result<T, Problem>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    Google,
    Microsoft,
}
impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
        }
    }
    pub fn token_url(self) -> &'static str {
        match self {
            Self::Google => "https://oauth2.googleapis.com/token",
            Self::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        }
    }
    fn list(self) -> &'static str {
        match self {
            Self::Google => {
                "https://www.googleapis.com/calendar/v3/users/me/calendarList?maxResults=250&minAccessRole=reader"
            }
            Self::Microsoft => "https://graph.microsoft.com/v1.0/me/calendars?$top=100",
        }
    }
    fn events(self, id: &str, start: DateTime<Utc>, end: DateTime<Utc>) -> String {
        let id = escape(id);
        let start = escape(&start.to_rfc3339_opts(SecondsFormat::Secs, true));
        let end = escape(&end.to_rfc3339_opts(SecondsFormat::Secs, true));
        match self {
            Self::Google => format!(
                "https://www.googleapis.com/calendar/v3/calendars/{id}/events?singleEvents=true&maxResults=1000&timeMin={start}&timeMax={end}"
            ),
            Self::Microsoft => format!(
                "https://graph.microsoft.com/v1.0/me/calendars/{id}/calendarView?startDateTime={start}&endDateTime={end}&$top=1000&$select=id,subject,start,end,isAllDay,isCancelled,originalStartTimeZone,location,bodyPreview,onlineMeeting,webLink,showAs,isReminderOn,reminderMinutesBeforeStart"
            ),
        }
    }
}

fn escape(value: &str) -> String {
    const PATH: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'~')
        .remove(b'.');
    utf8_percent_encode(value, PATH).to_string()
}

/// Safe for display. Never include URLs, response text, authentication codes, or tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Problem {
    Network,
    Timeout,
    Cancelled,
    Registration,
    Browser,
    Declined,
    SignIn,
    Permission,
    Response,
    InvalidPage,
    TimeZone,
    Storage,
    Limit,
    Selection,
    WrongAccount,
    Duplicate,
    Busy(Duration),
    Service(u16),
    Unsupported,
}
impl Problem {
    pub fn message(&self) -> String {
        match self {
            Self::Network => "Couldn’t reach the provider. Check the connection and try again.",
            Self::Timeout => "The request timed out. Please try again.",
            Self::Cancelled => "Cancelled. Your last completed sync is still available.",
            Self::Registration => "Check the desktop application registration and client details in Setup.",
            Self::Browser => "Couldn’t open sign-in. Check the default browser and local loopback access.",
            Self::Declined => "Calendar access was declined. Select Connect to try again.",
            Self::SignIn => "Sign-in has expired. Reconnect this account to resume syncing.",
            Self::Permission => "Check that the app has read-only calendar access. Your organization may require administrator approval.",
            Self::Response => "An unexpected provider response stopped the refresh. The saved calendar is unchanged.",
            Self::InvalidPage => "The provider returned an invalid or repeated continuation. Try again later.",
            Self::TimeZone => "A calendar time could not be interpreted safely. The last download is still available.",
            Self::Storage => "Couldn’t access protected account files. Check the Windows user and available storage.",
            Self::Limit => "This download exceeds the calendar limit. Choose fewer calendars.",
            Self::WrongAccount => "That sign-in belongs to another account. Sign in with the original account, or use Connect to add a different one.",
            Self::Duplicate => "This account is already connected. Choose Reconnect on the existing account to sign in again.",
            Self::Selection => "A selected calendar is unavailable. Update the calendar selection and retry.",
            Self::Busy(d) => return format!("The provider is busy. Try again in {} minute(s).",d.as_secs().div_ceil(60).max(1)),
            Self::Service(n) => return format!("The calendar provider returned HTTP {n}. Try again later."),
            Self::Unsupported => "Connecting a real account is disabled in the sample calendar.",
        }.to_owned()
    }
}

pub enum Request<'a> {
    Read {
        provider: Provider,
        url: &'a str,
        bearer: &'a str,
    },
    Token {
        provider: Provider,
        form: &'a str,
    },
}
pub struct Response {
    pub status: u16,
    pub body: Zeroizing<Vec<u8>>,
    pub retry_after: Option<String>,
}
impl Response {
    // Google can send a 403 for per-user throttling as well as permission
    // failures. Only inspect structured reason codes, never display or log
    // error text that can contain calendar data or login identifiers.
    fn rate_limited(&self) -> bool {
        if self.body.len() > 256 * 1024 {
            return false;
        }
        let Ok(data) = serde_json::from_slice::<Value>(&self.body) else {
            return false;
        };
        data["error"]["errors"].as_array().is_some_and(|errors| {
            errors.iter().any(|e| {
                matches!(
                    e["reason"].as_str(),
                    Some("userRateLimitExceeded" | "rateLimitExceeded" | "quotaExceeded")
                )
            })
        })
    }
    pub fn ensure_success(&self) -> Result<()> {
        match self.status {
            200 => Ok(()),
            401 => Err(Problem::SignIn),
            403 if !self.rate_limited() => Err(Problem::Permission),
            403 | 429 | 500..=599 => {
                let delay = self
                    .retry_after
                    .as_deref()
                    .and_then(|s| {
                        s.trim()
                            .parse::<u64>()
                            .ok()
                            .map(Duration::from_secs)
                            .or_else(|| {
                                httpdate::parse_http_date(s)
                                    .ok()?
                                    .duration_since(SystemTime::now())
                                    .ok()
                            })
                    })
                    .unwrap_or(Duration::from_secs(60));
                Err(Problem::Busy(delay.max(Duration::from_secs(1))))
            }
            other => Err(Problem::Service(other)),
        }
    }
}
pub trait Transport {
    fn send(&self, request: Request<'_>) -> Result<Response>;
    fn check(&self) -> Result<()> {
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub owner: Option<String>,
    pub color: String,
    #[serde(default)]
    pub popup_minutes: Option<i32>,
}
impl Source {
    pub fn local(&self, account: Uuid) -> Calendar {
        Calendar {
            id: format!("remote-{}", identity(account, &self.id, "").simple()),
            name: self.name.clone(),
            color: self.color.clone(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Account {
    pub id: Uuid,
    pub provider: Provider,
    pub label: String,
    pub sources: Vec<Source>,
    pub selected: BTreeSet<String>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub refreshed: DateTime<Utc>,
    pub events: Vec<Event>,
    #[serde(default)]
    pub updates: UpdateState,
    #[serde(default)]
    pub links: HashMap<Uuid, EventLinks>,
}
/// Per-calendar cursors are only serialized in the protected account cache.
/// Keep provider-issued tokens out of diagnostics.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateState {
    cursors: HashMap<String, String>,
}
impl std::fmt::Debug for UpdateState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpdateState")
            .field("calendars", &self.cursors.len())
            .finish()
    }
}
impl Account {
    pub fn primary(&self) -> Option<&Source> {
        self.sources.iter().find(|s| s.primary)
    }
    pub fn same_owner(&self, provider: Provider, sources: &[Source]) -> bool {
        self.provider == provider
            && self
                .primary()
                .zip(sources.iter().find(|s| s.primary))
                .is_some_and(|(a, b)| {
                    !a.id.is_empty()
                        && a.id == b.id
                        && match (&a.owner, &b.owner) {
                            (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
                            _ => true,
                        }
                })
    }
    pub fn calendars(&self) -> impl Iterator<Item = Calendar> + '_ {
        self.sources
            .iter()
            .filter(|s| self.selected.contains(&s.id))
            .map(|s| s.local(self.id))
    }
    pub fn counts(&self) -> HashMap<&str, usize> {
        let mut counts = HashMap::new();
        for event in &self.events {
            *counts.entry(event.calendar_id.as_str()).or_default() += 1;
        }
        counts
    }
}

fn identity(account: Uuid, calendar: &str, id: &str) -> Uuid {
    let mut hash = Sha256::new();
    hash.update(account.as_bytes());
    hash.update((calendar.len() as u64).to_le_bytes());
    hash.update(calendar.as_bytes());
    hash.update(id.as_bytes());
    Uuid::from_bytes(hash.finalize()[..16].try_into().unwrap())
}

fn text<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item.get(key)?.as_str().filter(|v| !v.trim().is_empty())
}
fn required<'a>(item: &'a Value, key: &str) -> Result<&'a str> {
    text(item, key).ok_or(Problem::Response)
}
fn clipped(value: &str, limit: usize) -> String {
    let mut remaining = limit;
    value
        .chars()
        .take_while(|c| {
            if let Some(n) = remaining.checked_sub(c.len_utf16()) {
                remaining = n;
                true
            } else {
                false
            }
        })
        .map(|c| if c == '\0' { ' ' } else { c })
        .collect()
}
fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or_default()
}

fn instant(point: &Value) -> Result<DateTime<Utc>> {
    let value = required(point, "dateTime")?;
    if let Ok(date) = DateTime::parse_from_rfc3339(value) {
        return Ok(date.to_utc());
    }
    // Both providers may send wall time with a separate named zone. Do not
    // guess an offset for ambiguous or skipped times during a DST change.
    let wall = value
        .parse::<NaiveDateTime>()
        .map_err(|_| Problem::Response)?;
    text(point, "timeZone")
        .and_then(zone)
        .and_then(|z| z.from_local_datetime(&wall).single())
        .map(|d| d.to_utc())
        .ok_or(Problem::TimeZone)
}

// Daymark schedules one local alert per event. Prefer the popup closest
// to the meeting within the app's one-week reminder horizon. Never convert
// an email reminder into a local notification.
fn lead(value: &Value) -> Option<i32> {
    let n = value.as_i64()?;
    (0..=10_080).contains(&n).then_some(n as i32)
}
fn popup(items: &Value) -> Option<i32> {
    items
        .as_array()?
        .iter()
        .filter(|r| text(r, "method") == Some("popup"))
        .filter_map(|r| lead(&r["minutes"]))
        .min()
}
fn map_event(provider: Provider, account: Uuid, source: &Source, item: &Value) -> Result<Event> {
    let google = provider == Provider::Google;
    let start = &item["start"];
    let end = &item["end"];
    let all_day = if google {
        text(start, "date").is_some()
    } else {
        flag(item, "isAllDay")
    };
    let mut event = Event {
        id: identity(account, &source.id, required(item, "id")?),
        title: clipped(
            text(item, if google { "summary" } else { "subject" }).unwrap_or("(Untitled)"),
            300,
        ),
        calendar_id: source.local(account).id,
        location: clipped(
            if google {
                text(item, "location")
            } else {
                text(&item["location"], "displayName")
            }
            .unwrap_or(""),
            1000,
        ),
        notes: clipped(
            text(item, if google { "description" } else { "bodyPreview" }).unwrap_or(""),
            10000,
        ),
        show_as_free: if google {
            text(item, "transparency") == Some("transparent")
        } else {
            text(item, "showAs") == Some("free")
        },
        reminder_minutes: if google {
            if flag(&item["reminders"], "useDefault") {
                source.popup_minutes
            } else {
                popup(&item["reminders"]["overrides"])
            }
        } else if flag(item, "isReminderOn") {
            lead(&item["reminderMinutesBeforeStart"])
        } else {
            None
        },
        all_day,
        ..Event::default()
    };
    if google && all_day {
        let date = |point: &Value| -> Result<_> {
            let d = required(point, "date")?
                .parse::<NaiveDate>()
                .map_err(|_| Problem::Response)?;
            Ok(d.and_time(chrono::NaiveTime::MIN))
        };
        event.start = date(start)?;
        event.end = date(end)?;
    } else {
        let first = instant(start)?;
        let last = instant(end)?;
        let name = if google {
            text(start, "timeZone")
        } else {
            text(item, "originalStartTimeZone").or_else(|| text(start, "timeZone"))
        }
        .unwrap_or("UTC");
        let z = match zone(name) {
            Some(z) => z,
            None if !all_day => chrono_tz::UTC,
            None => return Err(Problem::TimeZone),
        };
        event.start = first.with_timezone(&z).naive_local();
        event.end = last.with_timezone(&z).naive_local();
        if !all_day {
            event.time_zone_id = Some(z.name().to_owned());
            event.start_utc = Some(first);
            event.end_utc = Some(last);
        } else if event.start.time() != chrono::NaiveTime::MIN
            || event.end.time() != chrono::NaiveTime::MIN
        {
            // Some Graph responses report all-day dates as UTC midnight, even when the
            // original time zone is different. Keep the supplied exclusive date range.
            if first.time() != chrono::NaiveTime::MIN || last.time() != chrono::NaiveTime::MIN {
                return Err(Problem::TimeZone);
            }
            event.start = first.naive_utc();
            event.end = last.naive_utc();
        }
    }
    event.validate().map_err(|_| Problem::Response)?;
    Ok(event)
}
