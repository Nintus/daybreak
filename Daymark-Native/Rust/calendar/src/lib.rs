//! Calendar data, recurrence and provider synchronization without Windows UI dependencies.
pub use daymark_engine as engine;
pub mod oauth;
pub mod sync;
pub mod model;
pub mod quick;
pub mod ical;

use chrono_tz::Tz;

/// Accept IANA IDs from Google and Daymark, and Windows IDs from Microsoft Graph.
pub fn zone(name: &str) -> Option<Tz> {
    name.parse().ok().or_else(|| {
        name.parse::<windows_timezones::WindowsTimezone>().ok().map(Tz::from)
    })
}
pub mod reminders;
pub mod movement;
pub mod migration;
pub mod search;
pub mod planning;
