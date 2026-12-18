//! Small, bounded adapters for identity and settings metadata. No file
//! access, script evaluation, password import or server connections.
mod plist;
use crate::sync::Provider;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    Google,
    Microsoft,
    ICloud,
    CalDav,
    Other,
}
impl Service {
    pub fn online(&self) -> Option<Provider> {
        match self {
            Self::Google => Some(Provider::Google),
            Self::Microsoft => Some(Provider::Microsoft),
            _ => None,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
            Self::ICloud => "iCloud",
            Self::CalDav => "CalDAV",
            Self::Other => "Choose provider",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub source: String,
    pub login: String,
    pub service: Service,
}
#[derive(Clone, Debug, Default)]
pub struct Discovery {
    pub people: Vec<Identity>,
    pub durations: Vec<(String, i64)>,
    pub themes: Vec<(String, bool)>,
    pub files: Vec<PathBuf>,
    pub incomplete: bool,
}

fn provider(login: &str, url: &str, kind: &str) -> Service {
    let domain = login
        .rsplit_once('@')
        .map_or("", |(_, d)| d)
        .to_ascii_lowercase();
    let url = url.trim().to_ascii_lowercase();
    let kind = kind.to_ascii_lowercase();
    let host = url
        .parse::<http::Uri>()
        .ok()
        .filter(|u| matches!(u.scheme_str(), Some("https" | "http")))
        .and_then(|u| u.host().map(str::to_owned))
        .unwrap_or_default();
    let matches_domain = |suffix: &str| host == suffix || host.ends_with(&format!(".{suffix}"));
    if matches_domain("google.com")
        || matches_domain("googleapis.com")
        || host == "apidata.googleusercontent.com"
        || matches!(domain.as_str(), "gmail.com" | "googlemail.com")
        || kind == "google"
    {
        Service::Google
    } else if matches_domain("outlook.com")
        || matches_domain("office365.com")
        || matches_domain("microsoft.com")
        || host == "outlook.office.com"
        || matches!(
            domain.as_str(),
            "outlook.com" | "live.com" | "hotmail.com" | "msn.com"
        )
        || matches!(kind.as_str(), "exchange" | "msems" | "ews" | "microsoft")
    {
        Service::Microsoft
    } else if matches_domain("icloud.com")
        || matches!(domain.as_str(), "icloud.com" | "me.com" | "mac.com")
        || kind == "icloud"
    {
        Service::ICloud
    } else if kind == "caldav" {
        Service::CalDav
    } else {
        Service::Other
    }
}

pub fn email(s: &str) -> bool {
    let Some((user, host)) = s.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && user.len() <= 64
        && s.len() <= 254
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._%+-'".contains(&b))
}
impl Discovery {
    pub fn add(&mut self, source: &str, login: &str, url: &str, kind: &str) {
        let login = login.trim();
        if !email(login) || matches!(kind.to_ascii_lowercase().as_str(), "flexibits" | "todoist") {
            return;
        }
        let service = provider(login, url, kind);
        if let Some(existing) = self.people.iter_mut().find(|e| {
            e.login.eq_ignore_ascii_case(login)
                && (e.service == service
                    || e.service == Service::Other
                    || service == Service::Other)
        }) {
            if existing.service == Service::Other {
                existing.service = service
            }
            if !existing.source.split(", ").any(|s| s == source) {
                existing.source.push_str(", ");
                existing.source.push_str(source);
            }
            return;
        }
        if self.people.len() >= 200 {
            self.incomplete = true;
            return;
        }
        self.people.push(Identity {
            source: source.to_owned(),
            login: login.into(),
            service,
        });
    }
    pub fn outlook(&mut self, mut read: impl FnMut(&str) -> String) {
        let login = ["Email", "Email Address", "SMTP Email Address"]
            .iter()
            .map(|name| read(name))
            .find(|s| email(s.trim()));
        if let Some(login) = login {
            let mut url = read("SMTP Server");
            if !url.contains("://") {
                url.insert_str(0, "https://")
            }
            self.add("Outlook", &login, &url, &read("Service Name"));
        }
    }
    pub fn fantastical(&mut self, bytes: &[u8]) {
        if plist::accounts(bytes, self).is_none() {
            self.incomplete = true;
        }
    }
    pub fn fantastical_settings(&mut self, text: &str) {
        if text.len() > 4_000_000 {
            self.incomplete = true;
            return;
        }
        // Recognize only three literal key/value pairs. Never resolve a DTD,
        // invoke an XML processor or parse unrelated preference values.
        let value = |name: &str, tag: &str| {
            let key = format!("<key>{name}</key>");
            let (_, tail) = text.split_once(&key)?;
            let tail = tail.trim_start().strip_prefix(&format!("<{tag}>"))?;
            let (value, _) = tail.split_once(&format!("</{tag}>"))?;
            Some(value.trim())
        };
        if let Some(seconds) =
            value("DefaultEventDuration", "integer").and_then(|v| v.parse::<i64>().ok())
            && (60..=86400).contains(&seconds)
            && seconds % 60 == 0
        {
            self.durations.push(("Fantastical".into(), seconds / 60));
        }
        if let Some(theme) = value("LightThemeFile", "string")
            && Some(theme) == value("DarkThemeFile", "string")
            && matches!(theme, "dark.theme" | "light.theme")
        {
            self.themes
                .push(("Fantastical".into(), theme == "dark.theme"));
        }
    }
    pub fn thunderbird(&mut self, text: &str) {
        if text.len() > 4_000_000 {
            self.incomplete = true;
            return;
        }
        let mut records: BTreeMap<&str, BTreeMap<&str, String>> = BTreeMap::new();
        for line in text.lines().take(100_000) {
            let Some(body) = line
                .trim()
                .strip_prefix("user_pref(")
                .and_then(|s| s.strip_suffix(");"))
            else {
                continue;
            };
            let Some((key, value)) = body.split_once(',') else {
                continue;
            };
            let Some(key) = key
                .trim()
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
            else {
                continue;
            };
            let value = value.trim();
            if value.len() > 8192 {
                continue;
            }
            if key == "calendar.event.defaultlength" {
                if let Ok(n) = value.parse::<i64>()
                    && (1..=1440).contains(&n)
                {
                    self.durations.push(("Thunderbird".into(), n));
                }
                continue;
            }
            if key == "extensions.activeThemeID" {
                if matches!(
                    value,
                    "\"thunderbird-dark@mozilla.org\"" | "\"thunderbird-light@mozilla.org\""
                ) {
                    self.themes
                        .push(("Thunderbird".into(), value.contains("dark")));
                }
                continue;
            }
            let Some((record, field)) = key.rsplit_once('.') else {
                continue;
            };
            if !(record.starts_with("calendar.registry.")
                && matches!(field, "username" | "uri" | "type")
                || record.starts_with("mail.identity.") && field == "useremail"
                || record.starts_with("mail.server.")
                    && matches!(field, "userName" | "hostname" | "type"))
            {
                continue;
            }
            if records.len() >= 3000 {
                self.incomplete = true;
                break;
            }
            if let Ok(v) = serde_json::from_str::<String>(value) {
                records.entry(record).or_default().insert(field, v);
            }
        }
        for row in records.into_values() {
            let field = |name: &str| row.get(name).map(String::as_str).unwrap_or("");
            let mut url = field("uri").to_string();
            if url.is_empty() && !field("hostname").is_empty() {
                url = format!("https://{}", field("hostname"));
            }
            if let Some(path) = file_uri(&url)
                && self.files.len() < 100
            {
                self.files.push(path);
            }
            let login = ["useremail", "username", "userName"]
                .into_iter()
                .map(field)
                .find(|s| !s.is_empty())
                .unwrap_or("");
            self.add("Thunderbird", login, &url, field("type"));
        }
    }
}
fn file_uri(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file:///")?;
    if raw.contains(['?', '#', '\\']) {
        return None;
    }
    let value = percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .ok()?;
    if !value.get(0..1)?.as_bytes()[0].is_ascii_alphabetic()
        || value.get(1..3)? != ":/"
        || value[3..].contains([':', '\\', '\0'])
        || value.split('/').any(|s| matches!(s, ".." | "."))
        || !value.to_ascii_lowercase().ends_with(".ics")
    {
        return None;
    }
    Some(PathBuf::from(value.as_ref()))
}
