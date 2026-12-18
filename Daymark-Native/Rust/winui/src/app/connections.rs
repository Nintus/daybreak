use super::*;

use activity::{Attempt, Batch, Operation};
use daymark_calendar::sync::Failure;

impl Daymark {
    fn due(&self, account: &Account, now: Instant<Utc>) -> Option<Instant<Utc>> {
        self.activity
            .due(account, self.issues.get(&account.id), now)
    }
    pub fn next_attempt(&self, id: Uuid) -> Option<Instant<Tz>> {
        if !self.options.sync || self.paused.is_some() {
            return None;
        }
        self.due(self.account(id)?, Utc::now())
            .map(|d| d.with_timezone(&self.display))
    }
    pub fn provider_pause(&self, id: Uuid) -> Option<Instant<Tz>> {
        self.issues
            .get(&id)?
            .blocked_until(Utc::now())
            .map(|d| d.with_timezone(&self.display))
    }
    fn failure(&mut self, id: Uuid, problem: Problem) {
        let failure = Failure::after(self.issues.get(&id), problem, Utc::now());
        if accounts::store_failure(&self.profile, id, Some(&failure)).is_err() {
            self.error("Couldn’t remember the sync pause after restart. Your calendar download is unchanged.");
        }
        self.issues.insert(id, failure);
    }
    pub(super) fn review_registration(
        &mut self,
        provider: Provider,
        client: Registration,
    ) -> Check<()> {
        if self.profile.demo {
            return Err("Open your regular profile to set up a real account.");
        }
        if self.job.is_some() {
            return Err("Finish the active sync first.");
        }
        client.check(provider).map_err(
            |_| "Check the desktop application ID. For Microsoft, use the ID without braces.",
        )?;
        if self.accounts.iter().any(|a| a.provider == provider)
            || self.registrations.get(provider) != accounts::SetupStatus::Missing
        {
            self.ask(Confirm::Registration(provider, Arc::new(client)));
            Ok(())
        } else {
            self.save_registration(provider, &client)
        }
    }
    pub(super) fn save_registration(
        &mut self,
        provider: Provider,
        client: &Registration,
    ) -> Check<()> {
        if self.job.is_some() {
            return Err("Finish the active sync first.");
        }
        let result = accounts::configure(&self.profile, provider, client);
        self.registrations = accounts::Registrations::load(&self.profile);
        result.map_err(|_|"Couldn’t save and reopen the protected registration. Check available storage and try again.")?;
        self.client.clear();
        let affected: Vec<_> = self
            .accounts
            .iter()
            .filter(|a| a.provider == provider)
            .map(|a| a.id)
            .collect();
        let mut reconnect = 0;
        for &id in &affected {
            if !accounts::registration_matches(&self.profile, id, client) {
                self.failure(id, Problem::SignIn);
                reconnect += 1;
            } else if let Some(issue) = self.issues.get(&id)
                && matches!(issue.problem, Problem::Registration | Problem::SignIn)
            {
                let remaining = issue.after_repair(Utc::now());
                accounts::store_failure(&self.profile, id, remaining.as_ref()).map_err(
                    |_| "Registration saved. Couldn’t update the sync status. Try syncing again.",
                )?;
                if let Some(pause) = remaining {
                    self.issues.insert(id, pause);
                } else {
                    self.issues.remove(&id);
                }
            }
        }
        if affected.is_empty() {
            self.info(format!(
                "{} registration saved. Connect when you’re ready.",
                provider.name()
            ));
        } else {
            self.navigate(Page::Accounts);
            self.info(if reconnect>0{
                "Registration saved. Reconnect the affected accounts to resume sync. Your saved calendars are still here."
            }else{"Registration saved. Choose Sync now to check the connection."});
        }
        Ok(())
    }
    pub fn account(&self, id: Uuid) -> Option<&Arc<Account>> {
        self.accounts.iter().find(|a| a.id == id)
    }
    pub(super) fn launch(
        &mut self,
        ctx: &ComponentContext<Self>,
        action: Action,
        interactive: bool,
    ) {
        if self.job.is_some() {
            return;
        }
        if !interactive && !self.profile.demo {
            self.paused = platform::refresh::pause_reason(self.options.metered);
            if self.paused.is_some() {
                self.queue.clear();
                return;
            }
        }
        if self.profile.demo
            && action.id().is_none()
            && self
                .accounts
                .iter()
                .any(|a| a.provider == action.provider())
        {
            self.info("This sample account is already connected. Choose Sync now to refresh it.");
            return;
        }
        if let Some(id) = action.id()
            && let Some(retry) = self.provider_pause(id)
        {
            self.error(format!(
                "The provider requested a pause. Retry after {}.",
                retry.format("%b %-d, %H:%M:%S")
            ));
            return;
        }
        let tag = Uuid::new_v4();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let text = if self.profile.demo {
            format!("Loading {} sample…", action.provider().name())
        } else {
            match action {
                Action::Connect(_) | Action::SignIn(..) | Action::Reconnect(_) => format!(
                    "Complete {} sign-in in your browser…",
                    action.provider().name()
                ),
                _ => format!("Contacting {}…", action.provider().name()),
            }
        };
        self.job = Some(Job {
            tag,
            cancel,
            text,
            interactive,
            started: std::time::Instant::now(),
            provider: action.provider(),
            operation: Operation::for_action(&action),
        });
        let profile = self.profile.clone();
        let completion = ctx.completion();
        let _task = ctx.spawn_background(move |_| {
            let id = action.id();
            let result = accounts::run(&profile, action, stop, move |progress| {
                let _ = completion
                    .clone()
                    .complete(Message::Progress(tag, progress));
            });
            Message::SyncResult(tag, id, result.map(Arc::new))
        });
    }
    pub(super) fn schedule(&mut self, ctx: &ComponentContext<Self>, manual: bool) {
        if (!manual && (self.profile.demo || !self.options.sync))
            || self.job.is_some()
            || !self.queue.is_empty()
        {
            return;
        }
        if !manual && self.accounts.is_empty() {
            self.paused = None;
            return;
        }
        if self.paused.is_some() && !manual {
            self.paused = platform::refresh::pause_reason(self.options.metered);
            if self.paused.is_some() {
                return;
            }
        }
        let now = Utc::now();
        let mut skipped = 0;
        for a in &self.accounts {
            if !manual && self.due(a, now).is_none_or(|at| at > now) {
                continue;
            }
            if self.provider_pause(a.id).is_some() {
                skipped += 1;
                continue;
            }
            self.queue
                .push_back(Action::Refresh(a.clone(), a.selected.clone()));
        }
        if let Some(action) = self.queue.pop_front() {
            if manual && (!self.queue.is_empty() || skipped > 0) {
                self.activity.batch = Some(Batch {
                    skipped,
                    ..Default::default()
                });
            }
            self.launch(ctx, action, manual)
        } else if manual {
            self.info(if skipped > 0 {
                "The providers requested a pause. Check Accounts for retry times."
            } else {
                "No connections are ready to refresh."
            })
        }
    }
    fn finish(
        &mut self,
        ctx: &ComponentContext<Self>,
        tag: Uuid,
        id: Option<Uuid>,
        result: Result<Arc<Outcome>, Problem>,
    ) {
        if self.job.as_ref().is_none_or(|job| job.tag != tag) {
            return;
        }
        let Some(job) = self.job.take() else { return };
        if matches!(result, Err(Problem::Registration)) {
            self.registrations = accounts::Registrations::load(&self.profile);
        }
        let manual = job.interactive;
        let problem = match &result {
            Ok(result) if matches!(&**result, Outcome::Review(..)) => Some(Problem::Selection),
            Err(problem) => Some(problem.clone()),
            _ => None,
        };
        if let Some(batch) = &mut self.activity.batch {
            if problem.is_some() {
                batch.failed += 1;
            } else {
                batch.complete += 1;
            }
        }
        self.activity.last = Some(Attempt {
            provider: job.provider,
            operation: job.operation,
            manual,
            duration: job.started.elapsed(),
            problem,
        });
        match result {
            Ok(done) => match &*done {
                Outcome::Synced(account, changes) => {
                    let id = account.id;
                    self.activity.deferred.remove(&id);
                    self.activity.changes.insert(id, *changes);
                    self.issues.remove(&id);
                    self.pending_sources.remove(&id);
                    let _ = accounts::store_failure(&self.profile, id, None);
                    if let Some(previous) = self.accounts.iter_mut().find(|c| c.id == id) {
                        *previous = account.clone();
                    } else {
                        self.accounts.push(account.clone());
                    }
                    if self.page == Page::Details
                        && let Some(selected) = &self.current
                        && selected.calendar_id.starts_with("remote-")
                    {
                        let changed = self
                            .accounts
                            .iter()
                            .flat_map(|a| a.events.iter())
                            .find(|e| e.id == selected.id)
                            .cloned();
                        if changed.is_none() {
                            self.navigate(Page::Calendar);
                            self.info("That appointment is no longer on a connected calendar.");
                        }
                        self.current = changed;
                    }
                    let saved = self.transfer.consume(&self.profile, account);
                    self.reload();
                    self.check_reminders();
                    if manual {
                        if matches!(self.page, Page::Setup(_) | Page::Accounts)
                            || self.page == Page::Choose(id)
                        {
                            self.page = Page::Accounts
                        }
                        let events = account.events.len();
                        let calendars = account.selected.len();
                        self.info(format!(
                            "{} updated. {events} appointment{} across {calendars} calendar{}.",
                            account.label,
                            if events == 1 { "" } else { "s" },
                            if calendars == 1 { "" } else { "s" }
                        ));
                    }
                    if saved.is_err() {
                        self.error("Sync finished, but the imported sign-in suggestion couldn’t be removed.")
                    }
                }
                Outcome::Catalog(id, sources) | Outcome::Review(id, sources) => {
                    let missing = matches!(&*done, Outcome::Review(..));
                    if missing {
                        self.failure(*id, Problem::Selection);
                        self.pending_sources.insert(*id, sources.clone());
                    }
                    if self.page == Page::Choose(*id)
                        || (missing && manual && self.page == Page::Accounts)
                    {
                        if self.page != Page::Choose(*id) {
                            self.choose_calendars(*id);
                        }
                        self.selected.retain(|s| sources.iter().any(|c| c.id == *s));
                        self.sources = sources.clone();
                        self.info(if missing{"A calendar is no longer available. Review your selection before applying any changes."}
                            else{"Calendar list updated. Choose which calendars to keep on this PC."});
                    } else if missing && manual {
                        self.error(Problem::Selection.message());
                    }
                }
            },
            Err(problem) => {
                if let Some(id) = id {
                    match problem {
                        Problem::Cancelled | Problem::Declined => {
                            self.activity
                                .deferred
                                .insert(id, Utc::now() + Span::minutes(accounts::INTERVAL));
                        }
                        // A rejected alternate login must not disable a working download.
                        Problem::WrongAccount if job.operation == Operation::Reconnect => {}
                        _ => self.failure(id, problem.clone()),
                    }
                }
                if manual {
                    self.error(problem.message())
                }
            }
        }
        if let Some(action) = self.queue.pop_front() {
            self.launch(ctx, action, manual);
        } else if let Some(batch) = self.activity.batch.take() {
            let text = format!(
                "{} updated, {} need attention, {} paused. See Accounts for details.",
                batch.complete, batch.failed, batch.skipped
            );
            if batch.failed > 0 {
                self.error(text)
            } else {
                self.info(text)
            }
        }
    }
    fn choose_calendars(&mut self, id: Uuid) {
        if let Some(a) = self.account(id).cloned() {
            self.sources = self.pending_sources.get(&id).unwrap_or(&a.sources).clone();
            self.selected = a
                .selected
                .iter()
                .filter(|s| self.sources.iter().any(|c| &c.id == *s))
                .cloned()
                .collect();
            self.navigate(Page::Choose(id));
        }
    }
    pub(super) fn connection(&mut self, msg: Message, ctx: &ComponentContext<Self>) -> Check<()> {
        use Message::*;
        match msg {
            Metered(value) => {
                self.update_options(|o| o.metered = value)?;
                if self.options.sync {
                    self.schedule(ctx, false);
                }
            }
            Automatic(value) => {
                self.update_options(|o| o.sync = value)?;
                if value {
                    self.schedule(ctx, false);
                } else {
                    self.paused = None;
                    // A manually initiated Sync all owns its remaining queue.
                    if let Some(job) = &self.job
                        && !job.interactive
                    {
                        self.queue.clear();
                        job.cancel.store(true, Ordering::Release);
                    }
                }
            }
            Client(s) => self.client = s,
            Configure(provider) => {
                if self.job.is_some() {
                    return Err("Finish the active request first.");
                }
                let app = Registration {
                    client_id: self.client.trim().into(),
                    client_secret: String::new(),
                };
                self.review_registration(provider, app)?;
            }
            Meeting(id, kind) => {
                if self.profile.demo {
                    return Err("Sample links are for preview only.");
                }
                let links = self
                    .accounts
                    .iter()
                    .find_map(|a| a.links.get(&id))
                    .ok_or("The meeting link is no longer available.")?;
                platform::meeting(links, kind)
                    .map_err(|_| "Couldn’t open this event link in your browser.")?
            }
            OpenLink(url) => {
                platform::browser(url).map_err(|_| "Couldn’t open the default browser.")?
            }
            Connect(p) => {
                let hint = if self.page == crate::app::Page::Setup(p) {
                    self.transfer.hint(p).unwrap_or_default().to_owned()
                } else {
                    String::new()
                };
                self.launch(
                    ctx,
                    if self.profile.demo {
                        Action::Connect(p)
                    } else {
                        Action::SignIn(p, hint, self.accounts.clone())
                    },
                    true,
                )
            }
            Reconnect(id) => {
                if let Some(a) = self.account(id) {
                    self.launch(ctx, Action::Reconnect(a.clone()), true)
                }
            }
            RefreshAll => self.schedule(ctx, true),
            Refresh(id) => {
                if let Some(a) = self.account(id) {
                    self.launch(ctx, Action::Refresh(a.clone(), a.selected.clone()), true)
                }
            }
            Discover(id) => {
                if let Some(a) = self.account(id) {
                    self.launch(ctx, Action::Discover(a.clone()), true)
                }
            }
            Choose(id) => self.choose_calendars(id),
            SaveSelection => {
                if let crate::app::Page::Choose(id) = self.page
                    && let Some(a) = self.account(id)
                {
                    self.launch(ctx, Action::Refresh(a.clone(), self.selected.clone()), true);
                }
            }
            SwitchSource(id, value) => {
                if value {
                    if self.selected.len() >= 50 && !self.selected.contains(&id) {
                        return Err("Select up to 50 calendars per account.");
                    }
                    self.selected.insert(id);
                } else {
                    self.selected.remove(&id);
                }
            }
            Progress(tag, text) => {
                if let Some(job) = self.job.as_mut()
                    && job.tag == tag
                    && !job.cancel.load(Ordering::Acquire)
                {
                    job.text = text;
                }
            }
            Cancel => {
                self.queue.clear();
                self.activity.batch = None;
                if let Some(job) = &mut self.job {
                    job.cancel.store(true, Ordering::Release);
                    job.text = "Stopping after the current request…".into();
                }
            }
            SyncResult(tag, id, outcome) => self.finish(ctx, tag, id, outcome),
            _ => unreachable!(),
        }
        Ok(())
    }
}
