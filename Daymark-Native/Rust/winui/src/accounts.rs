use crate::{network::Web, platform, store::Profile};
use chrono::Utc;
use daymark_calendar::sync::{Changes, Failure};
use daymark_calendar::{
    oauth::{self, Registration},
    sync::{self, Account, Problem, Provider, Result, Source, SyncPlan, Transport},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    sync::{Arc, atomic::AtomicBool},
};
use uuid::Uuid;
use zeroize::Zeroize;

pub use daymark_calendar::sync::INTERVAL_MINUTES as INTERVAL;
pub type Selection = BTreeSet<String>;
#[derive(Serialize, Deserialize)]
struct Token {
    client: String,
    value: String,
}
impl Drop for Token {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}
#[derive(Serialize, Deserialize)]
struct Cache {
    version: u32,
    account: Account,
}

fn token_file(id: Uuid) -> String {
    format!("{id}.key")
}
fn failure_file(id: Uuid) -> String {
    format!("{id}.retry")
}
fn cache_file(id: Uuid) -> String {
    format!("{id}.calendar")
}
fn app_file(p: Provider) -> &'static str {
    match p {
        Provider::Google => "google.client",
        Provider::Microsoft => "microsoft.client",
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStatus {
    Missing,
    Ready,
    Unreadable,
}
impl SetupStatus {
    pub fn ready(self) -> bool {
        self == Self::Ready
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Missing => "Setup needed",
            Self::Ready => "Ready to sign in",
            Self::Unreadable => "Registration needs repair",
        }
    }
}

// Only the result is retained by the UI. Decrypt once at launch or after a
// deliberate change, never on every text, pointer or window update.
pub struct Registrations {
    google: SetupStatus,
    microsoft: SetupStatus,
}
impl Registrations {
    pub fn load(profile: &Profile) -> Self {
        Self {
            google: status(profile, Provider::Google),
            microsoft: status(profile, Provider::Microsoft),
        }
    }
    pub fn get(&self, p: Provider) -> SetupStatus {
        match p {
            Provider::Google => self.google,
            Provider::Microsoft => self.microsoft,
        }
    }
}
fn read_registration(profile: &Profile, p: Provider) -> Result<Registration> {
    if profile.demo {
        return Err(Problem::Unsupported);
    }
    let client: Registration = profile
        .load_private(app_file(p))
        .map_err(|_| Problem::Registration)?;
    client.check(p)?;
    Ok(client)
}
fn status(profile: &Profile, p: Provider) -> SetupStatus {
    if profile.demo {
        return SetupStatus::Missing;
    }
    match profile.vault().join(app_file(p)).try_exists() {
        Ok(false) => SetupStatus::Missing,
        Ok(true) if read_registration(profile, p).is_ok() => SetupStatus::Ready,
        _ => SetupStatus::Unreadable,
    }
}
pub fn configure(profile: &Profile, p: Provider, registration: &Registration) -> Result<()> {
    if profile.demo {
        return Err(Problem::Unsupported);
    }
    registration.check(p)?;
    profile.save_private(app_file(p), registration)?;
    let reopened = read_registration(profile, p).map_err(|_| Problem::Storage)?;
    if reopened.client_id != registration.client_id
        || reopened.client_secret != registration.client_secret
    {
        return Err(Problem::Storage);
    }
    Ok(())
}
pub fn clear_registration(profile: &Profile, p: Provider) -> Result<()> {
    profile.remove_private(app_file(p))
}

pub fn load(profile: &Profile) -> (Vec<Arc<Account>>, Vec<Uuid>, bool) {
    let mut accounts = vec![];
    let mut damaged = vec![];
    let entries = match fs::read_dir(profile.vault()) {
        Ok(entries) => entries,
        Err(e) => return (accounts, damaged, e.kind() != std::io::ErrorKind::NotFound),
    };
    let mut issue = false;
    for entry in entries {
        let Ok(entry) = entry else {
            issue = true;
            continue;
        };
        let path = entry.path();
        if path.extension().is_none_or(|s| s != "calendar") {
            continue;
        }
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str()?.parse::<Uuid>().ok())
        else {
            issue = true;
            continue;
        };
        match profile.load_private::<Cache>(&cache_file(id)) {
            Ok(cache)
                if cache.version == 1
                    && cache.account.id == id
                    && cache.account.events.len() <= 100_000
                    && cache
                        .account
                        .events
                        .iter()
                        .all(|e| e.calendar_id.starts_with("remote-") && e.validate().is_ok()) =>
            {
                accounts.push(Arc::new(cache.account))
            }
            _ => damaged.push(id),
        }
    }
    accounts.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.id.cmp(&b.id)));
    (accounts, damaged, issue)
}

pub fn disconnect(profile: &Profile, id: Uuid) -> Result<()> {
    profile.remove_private(&failure_file(id))?;
    profile.remove_private(&token_file(id))?;
    profile.remove_private(&cache_file(id))
}
/// Keep retry state separate from completed data. An interruption during a
/// failed request must never replace the previous complete download.
pub fn store_failure(profile: &Profile, id: Uuid, failure: Option<&Failure>) -> Result<()> {
    let path = failure_file(id);
    if let Some(failure) = failure {
        profile.save_private(&path, failure)
    } else {
        profile.remove_private(&path)
    }
}
pub fn load_failure(profile: &Profile, account: &Account) -> Option<Failure> {
    let failure = profile
        .load_private::<Failure>(&failure_file(account.id))
        .ok()?;
    (failure.last_attempt >= account.refreshed && failure.attempts > 0).then_some(failure)
}
pub fn registration_matches(profile: &Profile, id: Uuid, client: &Registration) -> bool {
    profile
        .load_private::<Token>(&token_file(id))
        .is_ok_and(|token| token.client == client.client_id)
}
#[derive(Clone)]
pub enum Action {
    Connect(Provider),
    SignIn(Provider, String, Vec<Arc<Account>>),
    Reconnect(Arc<Account>),
    Refresh(Arc<Account>, Selection),
    Discover(Arc<Account>),
}
impl Action {
    pub fn id(&self) -> Option<Uuid> {
        match self {
            Self::Connect(_) | Self::SignIn(..) => None,
            Self::Refresh(a, _) | Self::Discover(a) | Self::Reconnect(a) => Some(a.id),
        }
    }
    pub fn provider(&self) -> Provider {
        match self {
            Self::Connect(p) | Self::SignIn(p, ..) => *p,
            Self::Refresh(a, _) | Self::Discover(a) | Self::Reconnect(a) => a.provider,
        }
    }
}

#[derive(Clone)]
pub enum Outcome {
    Synced(Arc<Account>, Changes),
    Catalog(Uuid, Vec<Source>),
    Review(Uuid, Vec<Source>),
}

pub fn run(
    profile: &Profile,
    action: Action,
    stop: Arc<AtomicBool>,
    report: impl Fn(String),
) -> Result<Outcome> {
    if profile.demo {
        use crate::demo::provider::{SAMPLE, Sample};
        let moved = if let Action::Refresh(account, _) = &action {
            account.events.iter().any(|e| match account.provider {
                Provider::Google => {
                    e.title == "Piano lesson"
                        && e.start.time().format("%H:%M").to_string() == "14:30"
                }
                Provider::Microsoft => {
                    e.title == "Sprint planning" && e.start.time().format("%M").to_string() == "00"
                }
            })
        } else {
            false
        };
        let sample = Sample::new(moved, stop);
        return download(profile, &sample, SAMPLE, action, None, report);
    }
    let transport = Web::new(stop)?;
    authorized(profile, action, &transport, platform::browser, report)
}

// Keep authentication, key rotation and the final snapshot on one code path.
// Tests provide an in-memory transport and a synthetic browser callback.
fn authorized(
    profile: &Profile,
    action: Action,
    transport: &impl Transport,
    open: impl FnOnce(&str) -> Result<()>,
    report: impl Fn(String),
) -> Result<Outcome> {
    if profile.demo {
        return Err(Problem::Unsupported);
    }
    transport.check()?;
    let provider = action.provider();
    let client = read_registration(profile, provider)?;
    let interactive = matches!(
        action,
        Action::Connect(_) | Action::SignIn(..) | Action::Reconnect(_)
    );
    let grant = match &action {
        Action::Connect(_) => oauth::connect(transport, provider, &client, open)?,
        Action::SignIn(_, hint, _) => {
            oauth::connect_with_hint(transport, provider, &client, Some(hint), open)?
        }
        Action::Reconnect(account) => oauth::connect_with_hint(
            transport,
            provider,
            &client,
            account.primary().and_then(|s| s.owner.as_deref()),
            open,
        )?,
        Action::Refresh(a, _) | Action::Discover(a) => {
            let id = a.id;
            let key = token_file(id);
            let token: Token = profile.load_private(&key).map_err(|_| Problem::SignIn)?;
            if token.client != client.client_id {
                return Err(Problem::SignIn);
            }
            let grant = oauth::refresh(transport, provider, &client, &token.value)?;
            // A rotated refresh token must survive a cancelled or failed event download.
            if token.value != *grant.refresh {
                profile.save_private(
                    &key,
                    &Token {
                        client: client.client_id.clone(),
                        value: grant.refresh.to_string(),
                    },
                )?;
            }
            grant
        }
    };
    let key = interactive.then(|| Token {
        client: client.client_id.clone(),
        value: grant.refresh.to_string(),
    });
    transport.check()?;
    download(profile, transport, &grant.access, action, key, report)
}

fn download(
    profile: &Profile,
    transport: &impl Transport,
    bearer: &str,
    action: Action,
    key: Option<Token>,
    report: impl Fn(String),
) -> Result<Outcome> {
    let provider = action.provider();
    if let Action::Discover(account) = action {
        let sources = sync::discover(transport, provider, bearer)?;
        if account.primary().is_some() && !account.same_owner(provider, &sources) {
            return Err(Problem::WrongAccount);
        }
        return Ok(Outcome::Catalog(account.id, sources));
    }
    let id = action.id().unwrap_or_else(Uuid::new_v4);
    let (label, selected) = match &action {
        Action::Refresh(a, selection) => (a.label.as_str(), Some(selection)),
        Action::Reconnect(a) => (a.label.as_str(), Some(&a.selected)),
        _ => ("", None),
    };
    // Losing a subscribed calendar shouldn't force a disconnect or silently
    // discard its cached appointments. A verified reconnect can restore the
    // credential and let the user choose how to replace the download.
    let mut review = None;
    let check_owner = |sources: &[Source]| match &action {
        // Do not create an empty, unidentifiable "connected" account. The
        // primary calendar is also our identity check for future reconnects.
        Action::SignIn(..) | Action::Connect(_) if !sources.iter().any(|c| c.primary) => {
            Err(Problem::Response)
        }
        Action::Reconnect(old) if !old.same_owner(provider, sources) => Err(Problem::WrongAccount),
        Action::Refresh(old, _)
            if old.primary().is_some() && !old.same_owner(provider, sources) =>
        {
            Err(Problem::WrongAccount)
        }
        Action::SignIn(_, _, previous)
            if previous.iter().any(|a| a.same_owner(provider, sources)) =>
        {
            Err(Problem::Duplicate)
        }
        _ if selected
            .is_some_and(|ids| ids.iter().any(|id| !sources.iter().any(|c| &c.id == id))) =>
        {
            review = Some(sources.to_vec());
            Err(Problem::Selection)
        }
        _ => Ok(()),
    };
    report(format!("Checking {} calendars…", provider.name()));
    let previous = if let Action::Refresh(a, _) = &action {
        Some(a.as_ref())
    } else {
        None
    };
    let result = sync::refresh_checked(
        transport,
        bearer,
        SyncPlan {
            account: id,
            provider,
            label,
            selected,
            now: Utc::now(),
        },
        previous,
        check_owner,
        |i, total, name| report(format!("Downloading {i} of {total}   ·   {name}")),
    );
    if let Some(sources) = review {
        transport.check()?;
        if let (Action::Reconnect(_), Some(key)) = (&action, key) {
            profile.save_private(&token_file(id), &key)?;
        }
        return Ok(Outcome::Review(id, sources));
    }
    let mut account = result?;
    let old = match &action {
        Action::Refresh(a, _) | Action::Reconnect(a) => Some(a.as_ref()),
        _ => None,
    };
    let changes = Changes::between(old, &account);
    transport.check()?;
    account.refreshed = Utc::now();
    report("Saving the completed download…".into());
    transport.check()?;
    commit(profile, account, key).map(|a| Outcome::Synced(a, changes))
}
fn commit(profile: &Profile, account: Account, token: Option<Token>) -> Result<Arc<Account>> {
    let id = account.id;
    let existing = profile.vault().join(cache_file(id)).is_file();
    if let Some(ref token) = token {
        profile.save_private(&token_file(id), token)?
    }
    let cache = Cache {
        version: 1,
        account,
    };
    if let Err(error) = profile.save_private(&cache_file(id), &cache) {
        if token.is_some() && !existing {
            let _ = profile.remove_private(&token_file(id));
        }
        return Err(error);
    }
    Ok(Arc::new(cache.account))
}
#[cfg(test)]
mod tests;
#[cfg(test)]
mod protection {
    use super::*;
    #[test]
    fn windows_vault_roundtrip_failure_and_disconnect() {
        let temp = std::env::temp_dir().join(format!("daymark-qa-{}", Uuid::new_v4()));
        let (profile, lock) = Profile::at(temp.clone(), false).unwrap();
        let id = Uuid::new_v4();
        let test = Account {
            id,
            provider: Provider::Google,
            label: "daymark-fixture-owner".into(),
            selected: Default::default(),
            sources: vec![],
            events: vec![],
            updates: Default::default(),
            links: Default::default(),
            start: Utc::now(),
            end: Utc::now(),
            refreshed: Utc::now(),
        };
        let account = commit(
            &profile,
            test,
            Some(Token {
                client: "sample".into(),
                value: "daymark-fixture-key".into(),
            }),
        )
        .unwrap();
        let (saved, bad, issue) = load(&profile);
        assert!(!issue && bad.is_empty());
        assert_eq!(saved, [account]);
        for file in [token_file(id), cache_file(id)] {
            let bytes = fs::read(profile.vault().join(file)).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains("daymark-fixture"));
        }
        fs::write(profile.vault().join(cache_file(id)), b"corrupt").unwrap();
        assert_eq!(load(&profile).1, [id]);
        disconnect(&profile, id).unwrap();
        assert!(load(&profile).0.is_empty());
        assert!(!profile.vault().join(token_file(id)).exists());
        drop(lock);
        fs::remove_dir_all(temp).unwrap();
    }
}
