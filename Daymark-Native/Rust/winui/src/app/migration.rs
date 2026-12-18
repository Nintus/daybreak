use super::*;
use crate::discovery;
use daymark_calendar::{
    ical,
    migration::{Discovery, Identity, Service, email},
};
use std::collections::BTreeSet;

const LOGINS: &str = "suggestions.protected";

#[derive(Clone)]
pub enum Request {
    Scan,
    Scanned(Uuid, Check<Arc<Discovery>>),
    Login(usize, bool),
    File(usize, bool),
    Length(usize),
    Look(usize),
    Review,
    Prepared(Uuid, Check<Arc<Review>>),
    Use(Identity, Provider),
}

#[derive(Default)]
pub struct ImportState {
    pub logins: Vec<Identity>,
    pub damaged: bool,
    pub hint: Option<(Provider, String)>,
    pub found: Option<Arc<Discovery>>,
    pub busy: Option<Uuid>,
    pub people: BTreeSet<usize>,
    pub files: BTreeSet<usize>,
    pub duration: usize,
    pub theme: usize,
}

pub struct Review {
    original: Arc<Document>,
    next: Option<Document>,
    pub count: usize,
    pub files: usize,
    pub logins: Vec<Identity>,
    pub calendar: String,
    pub duration: Option<i64>,
    pub dark: Option<bool>,
}
impl Review {
    pub fn details(&self) -> String {
        let mut parts = vec![];
        if !self.logins.is_empty() {
            parts.push(format!("Save {} sign-in suggestion{} in Accounts. Each connection needs your approval in a browser.",
                self.logins.len(),if self.logins.len()==1{""}else{"s"}));
        }
        if self.files > 0 {
            parts.push(format!("Add {} new local appointment{} to {} from {} file{}. Previously imported IDs are skipped.",self.count,if self.count==1{""}else{"s"},self.calendar,self.files,if self.files==1{""}else{"s"}));
        }
        if let Some(n) = self.duration {
            parts.push(format!("New events will last {n} minutes by default."));
        }
        if let Some(dark) = self.dark {
            parts.push(format!(
                "Switch to the {} theme.",
                if dark { "Horizon" } else { "Paper" }
            ));
        }
        parts.push("The other apps and your online calendars will stay unchanged.".into());
        parts.join("\n\n")
    }
    fn prepare(
        mut self,
        files: Vec<PathBuf>,
        calendar: &str,
        demo: bool,
        date: Date,
    ) -> Check<Self> {
        if files.is_empty() {
            return Ok(self);
        }
        let mut next = (*self.original).clone();
        let mut size = 0;
        for path in &files {
            let bytes = if demo {
                format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:studio-class@example.test\r\nSUMMARY:Studio class\r\nDTSTART;VALUE=DATE:{}\r\nDTEND;VALUE=DATE:{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",date.format("%Y%m%d"),(date+Span::days(1)).format("%Y%m%d")).into_bytes()
            } else {
                discovery::read_calendar(path)?
            };
            size += bytes.len();
            if size > model::BACKUP_LIMIT {
                return Err("Choose up to 20 MB of calendar files per import.");
            }
            self.count += ical::append(&mut next, &bytes, calendar)?;
        }
        if self.count > 0 {
            self.next = Some(next);
        } else if self.logins.is_empty() && self.dark.is_none() && self.duration.is_none() {
            return Err("No new appointments found. Previously imported IDs are skipped.");
        }
        Ok(self)
    }
}
fn sample() -> Discovery {
    let mut found = Discovery::default();
    found.add("Fantastical", "alex@example.test", "", "google");
    found.add("Outlook", "casey@example.test", "", "msems");
    found.thunderbird(
        r#"user_pref("calendar.event.defaultlength", 45);
user_pref("extensions.activeThemeID", "thunderbird-dark@mozilla.org");"#,
    );
    found.files.push("Studio schedule.ics".into());
    found
}
fn matches_user(person: &Identity, account: &Account) -> bool {
    (person.service.online() == Some(account.provider) || person.service == Service::Other)
        && account.primary().is_some_and(|s| {
            s.owner
                .as_deref()
                .is_some_and(|o| o.eq_ignore_ascii_case(&person.login))
                || s.id.eq_ignore_ascii_case(&person.login)
        })
}
impl ImportState {
    pub fn load(profile: &Profile) -> Self {
        let mut state = Self::default();
        if profile.vault().join(LOGINS).try_exists().unwrap_or(true) {
            match profile.load_private::<Vec<Identity>>(LOGINS) {
                Ok(saved) if saved.len() <= 200 && saved.iter().all(|p| email(&p.login)) => {
                    state.logins = saved
                }
                _ => state.damaged = true,
            }
        }
        state
    }
    fn save(&mut self, profile: &Profile, people: Vec<Identity>) -> Check<()> {
        if self.damaged {
            return Err("The existing sign-in list can’t be opened. It hasn’t been replaced.");
        }
        if people.len() > 200 {
            return Err("Keep up to 200 saved account suggestions.");
        }
        if people.is_empty() {
            profile.remove_private(LOGINS)
        } else {
            profile.save_private(LOGINS, &people)
        }
        .map_err(|_| "Windows could not save the protected sign-in suggestions.")?;
        self.logins = people;
        Ok(())
    }
    pub(super) fn forget(&mut self, profile: &Profile, person: &Identity) -> Check<()> {
        let mut next = self.logins.clone();
        next.retain(|p| p != person);
        self.save(profile, next)
    }
    pub(super) fn consume(&mut self, profile: &Profile, account: &Account) -> Check<()> {
        let mut next = self.logins.clone();
        next.retain(|p| !matches_user(p, account));
        if self.logins.len() != next.len() {
            self.hint = None;
            self.save(profile, next)?;
        }
        Ok(())
    }
    pub fn hint(&self, provider: Provider) -> Option<&str> {
        self.hint
            .as_ref()
            .filter(|(p, _)| *p == provider)
            .map(|(_, s)| s.as_str())
    }
    pub fn discard(&mut self) {
        self.busy = None;
        self.found = None;
        self.people.clear();
        self.files.clear();
        self.duration = 0;
        self.theme = 0;
    }
    pub fn any(&self) -> bool {
        !self.people.is_empty() || !self.files.is_empty() || self.theme > 0 || self.duration > 0
    }
}
fn select(set: &mut BTreeSet<usize>, index: usize, add: bool) {
    if add {
        set.insert(index);
    } else {
        set.remove(&index);
    }
}
impl Daymark {
    pub fn known_login(&self, p: &Identity) -> bool {
        self.transfer
            .logins
            .iter()
            .any(|old| old.service == p.service && old.login.eq_ignore_ascii_case(&p.login))
            || self.accounts.iter().any(|a| matches_user(p, a))
    }
    pub(super) fn migration(
        &mut self,
        request: Request,
        ctx: &ComponentContext<Self>,
    ) -> Check<()> {
        let demo = self.profile.demo;
        if let Request::Use(person, p) = request {
            if self.page != Page::Accounts
                || !self.transfer.logins.contains(&person)
                || self.job.is_some()
            {
                return Ok(());
            }
            if person.service.online() != Some(p) && person.service != Service::Other {
                return Err("This account type isn’t supported for sync yet.");
            }
            if demo {
                self.launch(ctx, Action::Connect(p), true);
            } else if !self.registrations.get(p).ready() {
                self.navigate(Page::Setup(p));
                self.transfer.hint = Some((p, person.login));
            } else {
                self.launch(
                    ctx,
                    Action::SignIn(p, person.login, self.accounts.clone()),
                    true,
                );
            }
            return Ok(());
        }
        if self.page != Page::Migration {
            return Ok(());
        }
        let state = &mut self.transfer;
        match request {
            Request::Scanned(tag, result) if state.busy == Some(tag) => {
                state.busy = None;
                state.found = Some(result?);
            }
            Request::Prepared(tag, result) if state.busy == Some(tag) => {
                state.busy = None;
                self.ask(Confirm::ApplyImport(result?));
            }
            _ if state.busy.is_some() => {}
            Request::Scan => {
                state.discard();
                self.notice.clear();
                let tag = Uuid::new_v4();
                state.busy = Some(tag);
                let _task = ctx.spawn_background(move |_| {
                    let result = if demo {
                        Ok(sample())
                    } else {
                        discovery::scan()
                    };
                    Message::Import(Request::Scanned(tag, result.map(Arc::new)))
                });
            }
            Request::Login(i, add) => select(&mut state.people, i, add),
            Request::File(i, add) => select(&mut state.files, i, add),
            Request::Length(i) => state.duration = i,
            Request::Look(i) => state.theme = i,
            Request::Review => {
                if !state.any() {
                    return Err("Select something to import first.");
                }
                let Some(found) = &state.found else {
                    return Ok(());
                };
                let files = state
                    .files
                    .iter()
                    .filter_map(|i| found.files.get(*i).cloned())
                    .collect::<Vec<_>>();
                let logins = state
                    .people
                    .iter()
                    .filter_map(|i| found.people.get(*i).cloned())
                    .collect::<Vec<_>>();
                let duration = state
                    .duration
                    .checked_sub(1)
                    .and_then(|i| found.durations.get(i))
                    .map(|p| p.1);
                let dark = state
                    .theme
                    .checked_sub(1)
                    .and_then(|i| found.themes.get(i))
                    .map(|p| p.1);
                let tag = Uuid::new_v4();
                state.busy = Some(tag);
                let calendar = self.default_calendar();
                let date = self.date;
                let review = Review {
                    original: self.library.doc.clone(),
                    next: None,
                    count: 0,
                    files: files.len(),
                    logins,
                    calendar: self.calendar_name(&calendar).to_string(),
                    duration,
                    dark,
                };
                let _task = ctx.spawn_background(move |_| {
                    Message::Import(Request::Prepared(
                        tag,
                        review.prepare(files, &calendar, demo, date).map(Arc::new),
                    ))
                });
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn apply_import(&mut self, review: &Review) -> Check<()> {
        if !Arc::ptr_eq(&review.original, &self.library.doc) {
            return Err("Your calendar changed. Review the import again.");
        }
        let mut logins = self.transfer.logins.clone();
        logins.extend(
            review
                .logins
                .iter()
                .filter(|p| !self.known_login(p))
                .cloned(),
        );
        let added = logins.len() - self.transfer.logins.len();
        if added > 0 {
            self.transfer.save(&self.profile, logins)?;
        }
        if let Some(next) = &review.next {
            if let Err(err) = self.library.save(next.clone()) {
                return Err(if added > 0 {
                    "Sign-in suggestions were saved. Calendar files and settings were not imported."
                } else {
                    err
                });
            }
            self.reload();
            self.check_reminders();
        }
        let mut preferences = self.options.clone();
        if let Some(value) = review.duration {
            preferences.duration = value;
        }
        if let Some(dark) = review.dark {
            preferences.theme = if dark { Theme::Horizon } else { Theme::Paper };
        }
        if review.duration.is_some() || review.dark.is_some() {
            self.profile.put("windows.json",&preferences).map_err(|_|"Couldn’t save the settings. Any selected sign-ins and appointments were already saved.")?;
            self.options = preferences;
        }
        self.navigate(if added > 0 {
            Page::Accounts
        } else {
            Page::Calendar
        });
        let mut note = String::from("Import complete.");
        if added > 0 {
            note.push_str(&format!(
                " {added} sign-in suggestion{} saved.",
                if added == 1 { "" } else { "s" }
            ));
        }
        if review.count > 0 {
            note.push_str(&format!(
                " {} appointment{} added to {}.",
                review.count,
                if review.count == 1 { "" } else { "s" },
                review.calendar
            ));
        }
        self.info(note);
        Ok(())
    }
}
