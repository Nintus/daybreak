use super::*;

/// Only structured provider fields qualify. Never search free-form notes
/// for URLs or open a browser while downloading a calendar.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventLinks {
    join: Option<String>,
    source: Option<String>,
}
impl std::fmt::Debug for EventLinks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventLinks")
            .field("join", &self.join.is_some())
            .field("source", &self.source.is_some())
            .finish()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Destination {
    Meet,
    Teams,
    Calendar,
    Outlook,
}
impl Destination {
    pub fn title(self) -> &'static str {
        match self {
            Self::Meet => "Join Google Meet",
            Self::Teams => "Join Teams",
            Self::Calendar => "Open in Google Calendar",
            Self::Outlook => "Open in Outlook",
        }
    }
    fn permits(self, raw: &str) -> bool {
        if raw.len() > 4096
            || !raw.starts_with("https://")
            || raw.contains(['\\', '"', '<', '>', '#'])
            || !raw.bytes().all(|b| b.is_ascii_graphic())
        {
            return false;
        }
        let Ok(uri) = raw.parse::<Uri>() else {
            return false;
        };
        let Some(authority) = uri.authority() else {
            return false;
        };
        let host = authority.as_str();
        let path = uri.path();
        if path.split('/').any(|s| matches!(s, "." | "..")) || path.to_lowercase().contains("%2e") {
            return false;
        }
        match self {
            Self::Meet => {
                host == "meet.google.com"
                    && path.len() > 1
                    && (path[1..]
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        || path.starts_with("/lookup/"))
            }
            Self::Teams => {
                matches!(
                    host,
                    "teams.microsoft.com" | "teams.live.com" | "teams.cloud.microsoft"
                ) && ["/l/meetup-join/", "/meet/", "/l/meeting/"]
                    .iter()
                    .any(|prefix| path.starts_with(prefix))
            }
            Self::Calendar => {
                matches!(host, "www.google.com" | "calendar.google.com")
                    && (path == "/calendar" || path.starts_with("/calendar/"))
            }
            Self::Outlook => {
                matches!(
                    host,
                    "outlook.office.com"
                        | "outlook.office365.com"
                        | "outlook.live.com"
                        | "outlook.cloud.microsoft"
                ) && (path.starts_with("/calendar/") || path.starts_with("/owa/") || path == "/owa")
            }
        }
    }
}
impl EventLinks {
    pub fn url(&self, kind: Destination) -> Option<&str> {
        let value = match kind {
            Destination::Meet | Destination::Teams => self.join.as_deref(),
            _ => self.source.as_deref(),
        }?;
        kind.permits(value).then_some(value)
    }
    pub(super) fn from_event(provider: Provider, item: &Value) -> Option<Self> {
        let (call, origin, join, source) = match provider {
            Provider::Google => {
                let link = text(item, "hangoutLink").or_else(|| {
                    item["conferenceData"]["entryPoints"]
                        .as_array()?
                        .iter()
                        .find(|v| text(v, "entryPointType") == Some("video"))
                        .and_then(|v| text(v, "uri"))
                });
                (
                    Destination::Meet,
                    Destination::Calendar,
                    link,
                    text(item, "htmlLink"),
                )
            }
            Provider::Microsoft => (
                Destination::Teams,
                Destination::Outlook,
                text(&item["onlineMeeting"], "joinUrl"),
                text(item, "webLink"),
            ),
        };
        let join = join.filter(|v| call.permits(v)).map(str::to_owned);
        let source = source.filter(|v| origin.permits(v)).map(str::to_owned);
        if join.is_none() && source.is_none() {
            None
        } else {
            Some(Self { join, source })
        }
    }
}
