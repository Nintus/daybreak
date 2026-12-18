use super::*;
use crate::store::read;
use daymark_calendar::model::BACKUP_LIMIT;
use std::path::Path;

impl Daymark {
    pub(super) fn recover(&mut self, source: Option<Arc<Document>>) -> Check<()> {
        if self.recovery.is_none() {
            return Err("The calendar is already open.");
        }
        let message = if let Some(doc) = source {
            match self.library.recover(doc)? {
                Some(name) => format!(
                    "Restored the calendar. The original is in the recovery folder as {name}."
                ),
                None => "Restored the calendar.".into(),
            }
        } else {
            self.library.retry()?;
            "Your local calendar is available again.".into()
        };
        self.recovery = None;
        self.available_backup = None;
        self.navigate(Page::Calendar);
        self.committed(&message);
        Ok(())
    }
    fn committed(&mut self, message: &str) {
        self.reload();
        self.check_reminders();
        self.info(message);
    }
    pub(super) fn file(&mut self, kind: FileKind, path: &Path) -> Check<()> {
        match kind {
            FileKind::Report => {
                if self.page != Page::Diagnostics || self.activity.preview.is_empty() {
                    return Err("Review the report before saving.");
                }
                self.profile
                    .export(path, self.activity.preview.as_bytes())?;
                self.info("Report saved on this PC. Nothing was sent.");
            }
            FileKind::Google => {
                if self.job.is_some() {
                    return Err("Finish the current request first.");
                }
                let data = zeroize::Zeroizing::new(read(path, 65536)?);
                let app = Registration::google_file(&data).map_err(
                    |_| "Choose the original Google Desktop app JSON with an installed client.",
                )?;
                self.review_registration(Provider::Google, app)?;
            }
            FileKind::SaveProfile => {
                let bytes = backup::Archive::encode(
                    &self.library.doc,
                    &self.options,
                    self.include_preferences,
                )?;
                self.profile.export(path, &bytes)?;
                self.info("Local profile saved. Keep this file private. Account downloads and sign-ins are excluded.");
            }
            FileKind::ReadProfile => {
                let archive = backup::Archive::decode(&read(path, backup::LIMIT)?)?;
                self.ask(if self.recovery.is_some() {
                    Confirm::Recover(Arc::new(archive.into_document()))
                } else {
                    Confirm::Profile(Arc::new(archive))
                });
            }
            FileKind::ReadBackup => {
                let doc = Document::from_backup(&read(path, BACKUP_LIMIT)?)?;
                self.ask(if self.recovery.is_some() {
                    Confirm::Recover(Arc::new(doc))
                } else {
                    Confirm::Restore(Arc::new(doc))
                });
            }
            FileKind::SaveBackup => {
                self.profile.export(path, &self.library.doc.backup()?)?;
                self.info("Local backup saved. Connected calendars and credentials are excluded.");
            }
            FileKind::ReadIcs => {
                let data = read(path, BACKUP_LIMIT)?;
                let mut next = (*self.library.doc).clone();
                let result =
                    daymark_calendar::ical::import(&mut next, &data, &self.default_calendar())?;
                self.ask(Confirm::Import(Arc::new(next), result));
            }
            FileKind::SaveIcs => {
                let range = self.export.range()?;
                let text = daymark_calendar::ical::export_selected(
                    &self.library.doc,
                    range.first,
                    range.days,
                    self.display,
                    self.export.calendar.as_deref(),
                )?;
                self.profile.export(path, text.as_bytes())?;
                self.info("Exported local appointments. Connected events and tasks are excluded.");
            }
        }
        Ok(())
    }
    pub fn default_calendar(&self) -> String {
        let calendars = &self.library.doc.calendars;
        calendars
            .iter()
            .find(|c| c.id == self.options.calendar && !self.options.hidden.contains(&c.id))
            .or_else(|| {
                calendars
                    .iter()
                    .find(|c| !self.options.hidden.contains(&c.id))
            })
            .unwrap_or(&calendars[0])
            .id
            .clone()
    }
    pub(super) fn ask(&mut self, confirm: Confirm) {
        self.confirm = Some(confirm);
        self.previous = self.page;
        self.page = Page::Confirm;
        self.notice.clear();
    }
    fn confirmed(&mut self) -> Check<()> {
        let Some(confirm) = self.confirm.take() else {
            return Ok(());
        };
        self.page = self.previous;
        match confirm {
            Confirm::Registration(provider, client) => self.save_registration(provider, &client)?,
            Confirm::Profile(archive) => {
                archive.apply(&mut self.library, &mut self.options)?;
                self.after_layout();
                self.check_reminders();
                self.info("Restored local profile. Ctrl+Z to undo. Recovery copy saved in the recovery folder.");
            }
            Confirm::Recover(doc) => self.recover(Some(doc))?,
            Confirm::ApplyImport(review) => self.apply_import(&review)?,
            Confirm::ForgetLogin(person) => {
                self.transfer.forget(&self.profile, &person)?;
                self.info("Removed this sign-in suggestion. Your online accounts are unchanged.");
            }
            Confirm::Disconnect(id) => {
                if self.job.is_some() {
                    return Err("Finish the active sync before disconnecting.");
                }
                accounts::disconnect(&self.profile, id).map_err(
                    |_| "Couldn’t remove all saved data for this account. Retry the disconnect.",
                )?;
                self.accounts.retain(|a| a.id != id);
                self.broken.retain(|i| *i != id);
                self.issues.remove(&id);
                self.pending_sources.remove(&id);
                self.activity.changes.remove(&id);
                self.activity.deferred.remove(&id);
                self.activity.last = None;
                self.sources.clear();
                self.selected.clear();
                if self.accounts.is_empty() {
                    self.paused = None;
                }
                self.current = None;
                self.results.clear();
                self.reload();
                self.check_reminders();
                self.info("Disconnected on this PC. Online calendars are unchanged.");
            }
            Confirm::ForgetApp(provider) => {
                if self.job.is_some() || self.accounts.iter().any(|a| a.provider == provider) {
                    return Err("Disconnect accounts using this registration first.");
                }
                accounts::clear_registration(&self.profile, provider)
                    .map_err(|_| "Couldn’t remove the registration.")?;
                self.registrations = accounts::Registrations::load(&self.profile);
                self.info("Removed the desktop registration from this PC.");
            }
            Confirm::Restore(doc) | Confirm::Import(doc, _) => {
                self.library.save((*doc).clone())?;
                self.navigate(Page::Calendar);
                self.committed("Calendar saved. Undo is available in Settings.");
            }
            Confirm::Delete(series) => {
                let item = self.current.clone().ok_or("Choose an appointment first.")?;
                if item.calendar_id.starts_with("remote-") {
                    return Err("Connected calendars are read-only.");
                }
                let mut doc = (*self.library.doc).clone();
                if item.series_id.is_some() && !series {
                    doc.save_event(
                        Event {
                            is_cancelled: true,
                            ..item
                        },
                        false,
                    )?
                } else {
                    doc.delete_event(item.series_id.unwrap_or(item.id));
                }
                self.library.save(doc)?;
                self.page = Page::Calendar;
                self.committed("Appointment deleted. Undo is available in Settings.");
            }
            Confirm::Reset => self.save_draft(true)?,
            Confirm::DeleteTask(id) => {
                let mut doc = (*self.library.doc).clone();
                doc.tasks.retain(|t| t.id != id);
                self.library.save(doc)?;
                self.page = Page::Tasks;
                self.committed("Task removed. Any scheduled time block stays on your calendar.");
            }
            Confirm::DeleteCalendar(id) => {
                let mut doc = (*self.library.doc).clone();
                if doc.calendars.len() <= 1 || doc.events.iter().any(|e| e.calendar_id == id) {
                    return Err("Move the calendar’s events first and keep at least one calendar.");
                }
                doc.calendars.retain(|c| c.id != id);
                self.library.save(doc)?;
                self.navigate(Page::Calendars);
                self.committed("Empty calendar removed.");
            }
            Confirm::DeleteSet(i) => {
                if i < self.options.sets.len() {
                    self.options.sets.remove(i);
                    self.options.active = None;
                    self.preferences()?;
                }
            }
        }
        Ok(())
    }
    fn save_draft(&mut self, reset: bool) -> Check<()> {
        let item = self.draft.build()?;
        let mut doc = (*self.library.doc).clone();
        if !doc.calendars.iter().any(|c| c.id == item.calendar_id) {
            return Err("Select a local calendar.");
        }
        if !reset
            && doc.events.iter().any(|e| e.series_id == Some(item.id))
            && doc
                .events
                .iter()
                .any(|e| e.id == item.id && !e.same_schedule(&item))
        {
            self.ask(Confirm::Reset);
            return Ok(());
        }
        let day = model::project(&item, self.display).start.date();
        if let Some(id) = self.block {
            let task = doc
                .tasks
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or("Task unavailable.")?;
            if item.all_day || item.recurrence.is_some() {
                return Err("Use a timed appointment without repeats for a task.");
            }
            task.scheduled_event_id = Some(item.id);
        }
        let calendar_id = item.calendar_id.clone();
        doc.save_event(item, reset)?;
        self.library.save(doc)?;
        self.block = None;
        self.show_date(day);
        self.notice.clear();
        if self.options.hidden.contains(&calendar_id) {
            self.info("Saved to a hidden calendar. Use the sidebar to display it.")
        }
        self.check_reminders();
        Ok(())
    }
    pub(super) fn new_draft(&mut self, date: Date, minute: u32, duration: i64) {
        self.block = None;
        self.draft = Draft::new(
            date,
            minute,
            duration,
            self.display,
            &self.default_calendar(),
        );
        self.draft.reminder = self
            .options
            .default_reminder
            .map(|n| n.to_string())
            .unwrap_or_default();
        self.navigate(Page::Edit);
    }
    fn edit(&mut self, series: bool) -> Check<()> {
        let current = self.current.as_ref().ok_or("Select an appointment.")?;
        if current.calendar_id.starts_with("remote-") {
            return Err("Provider events are read-only.");
        }
        let mut event = current.clone();
        if let Some(master) = event.series_id {
            if series {
                event = self
                    .library
                    .doc
                    .events
                    .iter()
                    .find(|e| e.id == master)
                    .ok_or("The series is missing.")?
                    .clone();
            } else if event.id == master {
                event.id = Uuid::new_v4();
            }
        }
        self.block = None;
        self.draft = Draft::from(event);
        self.navigate(Page::Edit);
        Ok(())
    }
    fn activate(&mut self, chosen: Option<usize>) -> Check<()> {
        if let Some(set) = chosen.and_then(|i| self.options.sets.get(i)) {
            self.options.hidden = self
                .calendars
                .iter()
                .filter(|c| !set.visible.contains(&c.id))
                .map(|c| c.id.clone())
                .collect();
            self.options.calendar = set.default.clone();
            self.options.show_tasks = set.show_tasks;
            self.options.task_list = set.task_list.clone();
        } else {
            self.options.hidden.clear();
            self.options.show_tasks = true;
            self.options.task_list = None;
        }
        self.options.active = chosen;
        self.preferences()?;
        self.reload();
        Ok(())
    }
    fn save_set(&mut self) -> Check<()> {
        if self.set_name.trim().is_empty()
            || self.set_name.chars().any(char::is_control)
            || self.set_name.chars().count() > 64
            || self.options.sets.len() >= 40
            || self
                .options
                .sets
                .iter()
                .any(|s| s.name.to_lowercase() == self.set_name.trim().to_lowercase())
        {
            return Err("Give the set a unique name, up to 64 characters. You can save 40 sets.");
        }
        let visible: HashSet<_> = self
            .calendars
            .iter()
            .filter(|c| !self.options.hidden.contains(&c.id))
            .map(|c| c.id.clone())
            .collect();
        if visible.is_empty() {
            return Err("Make at least one calendar visible.");
        }
        self.options.sets.push(Set {
            name: self.set_name.trim().into(),
            visible,
            default: self.default_calendar(),
            show_tasks: self.options.show_tasks,
            task_list: self.options.task_list.clone(),
        });
        self.set_name.clear();
        self.options.active = Some(self.options.sets.len() - 1);
        self.preferences()
    }
    fn save_calendar(&mut self) -> Check<()> {
        let mut doc = (*self.library.doc).clone();
        let mut item = self.calendar_edit.clone();
        item.name = item.name.trim().into();
        if item.name.is_empty()
            || doc
                .calendars
                .iter()
                .any(|c| c.id != item.id && c.name.to_lowercase() == item.name.to_lowercase())
        {
            return Err("Give your calendar a unique name.");
        }
        if item.id.is_empty() {
            item.id = Uuid::new_v4().to_string();
            doc.calendars.push(item);
        } else if let Some(c) = doc.calendars.iter_mut().find(|c| c.id == item.id) {
            *c = item;
        }
        self.library.save(doc)?;
        self.navigate(Page::Calendars);
        self.committed("Saved calendar.");
        Ok(())
    }
    fn save_task(&mut self) -> Check<()> {
        let mut doc = (*self.library.doc).clone();
        let mut item = self.task.clone();
        item.title = item.title.trim().into();
        self.task_metadata(&mut item)?;
        item.due_date = if self.task_date.trim().is_empty() {
            None
        } else {
            Some(
                self.task_date
                    .trim()
                    .parse()
                    .map_err(|_| "Use YYYY-MM-DD or leave the due date blank.")?,
            )
        };
        let list = item.list.clone();
        let done = item.is_completed;
        if let Some(t) = doc.tasks.iter_mut().find(|t| t.id == item.id) {
            *t = item
        } else {
            doc.tasks.push(item)
        }
        self.library.save(doc)?;
        self.tasks.text.clear();
        if self.tasks.list.is_some() {
            self.tasks.list = Some(list);
        }
        self.tasks.view = if done {
            planning::TaskView::Done
        } else {
            planning::TaskView::Open
        };
        self.page = Page::Tasks;
        self.committed("Task saved.");
        Ok(())
    }
    pub fn check_reminders(&mut self) {
        let zone = device_zone();
        self.reminder_zone = zone;
        self.next_reminder = None;
        if !self.options.reminders {
            self.due.clear();
            return;
        }
        let downloads = self
            .accounts
            .iter()
            .flat_map(|a| a.events.iter())
            .filter(|e| self.options.reminder_calendars.contains(&e.calendar_id));
        match daymark_calendar::reminders::plan_with_downloads(
            &self.library.doc,
            downloads,
            Utc::now(),
            zone,
            &self.reminders,
        ) {
            Ok(plan) => {
                if crate::tray::hidden()
                    && plan
                        .alerts
                        .iter()
                        .any(|(key, _)| !self.due.iter().any(|(old, _)| old == key))
                {
                    if self.checking {
                        self.check_alerts += 1;
                    } else {
                        crate::tray::reminder();
                    }
                }
                self.next_reminder = plan.next;
                self.due = plan.alerts;
            }
            Err(error) => {
                self.error(error);
                self.next_reminder = Some(Utc::now() + Span::hours(1));
            }
        }
    }
    pub(super) fn local(&mut self, msg: Message) -> Check<()> {
        use Message::*;
        match msg {
            Ask(c) => self.ask(c),
            No => {
                self.confirm = None;
                self.page = self.previous;
            }
            Yes => self.confirmed()?,
            Undo(redo) => {
                if self.library.history(redo, &mut self.options)? {
                    self.after_layout();
                } else {
                    self.navigate(crate::app::Page::Calendar);
                }
                self.committed(if redo {
                    "Change reapplied."
                } else {
                    "Change undone."
                });
            }
            Edit(scope) => self.edit(scope)?,
            New(date, minute) => self.new_draft(date, minute, self.options.duration),
            Set(field, value) => self.draft.set(field, value),
            SaveEvent => self.save_draft(false)?,
            Quick(s) => self.quick = s,
            ParseQuick => {
                let mut e = daymark_calendar::quick::parse(
                    &self.quick,
                    today(self.display),
                    self.options.duration,
                    &self.default_calendar(),
                )?;
                if e.reminder_minutes.is_none() {
                    e.reminder_minutes = self.options.default_reminder;
                }
                e.anchor(Some(self.display), false, false)?;
                self.block = None;
                self.draft = Draft::from(e);
                self.navigate(crate::app::Page::Edit);
            }
            ChangeCalendar(i) => {
                self.calendar_edit =
                    self.library
                        .doc
                        .calendars
                        .get(i)
                        .cloned()
                        .unwrap_or(Calendar {
                            id: String::new(),
                            name: String::new(),
                            color: "Blue".into(),
                        })
            }
            CalendarName(name) => self.calendar_edit.name = name,
            CalendarColor(i) => {
                if let Some(name) = model::COLORS.get(i) {
                    self.calendar_edit.color = (*name).into();
                }
            }
            SaveCalendar => self.save_calendar()?,
            DefaultCalendar(i) => {
                if let Some(calendar) = self.library.doc.calendars.get(i) {
                    self.options.calendar = calendar.id.clone();
                    self.options.active = None;
                    self.preferences()?;
                }
            }
            SetName(name) => self.set_name = name,
            SaveSet => self.save_set()?,
            ActivateSet(i) => self.activate(i)?,
            NewTask => {
                self.task = Task {
                    id: Uuid::new_v4(),
                    list: self
                        .tasks
                        .list
                        .clone()
                        .or_else(|| self.options.task_list.clone())
                        .unwrap_or_default(),
                    ..Task::default()
                };
                self.tasks.estimate.clear();
                self.task_date.clear();
                self.navigate(crate::app::Page::TaskEdit);
            }
            EditTask(id) => {
                if let Some(t) = self.library.doc.tasks.iter().find(|t| t.id == id) {
                    self.tasks.estimate = t
                        .estimate_minutes
                        .map(|n| n.to_string())
                        .unwrap_or_default();
                    self.task = t.clone();
                    self.task_date = t.due_date.map(|d| d.to_string()).unwrap_or_default();
                    self.navigate(crate::app::Page::TaskEdit);
                }
            }
            TaskTitle(s) => self.task.title = s,
            TaskDate(s) => self.task_date = s,
            TaskNotes(s) => self.task.notes = s,
            TaskImportant(b) => self.task.is_important = b,
            TaskDone(..) if self.page == crate::app::Page::Confirm || self.editing() => {}
            TaskDone(id, b) => {
                let mut doc = (*self.library.doc).clone();
                if let Some(task) = doc.tasks.iter_mut().find(|t| t.id == id)
                    && task.is_completed != b
                {
                    task.is_completed = b;
                    self.library.save(doc)?;
                    self.reload();
                }
            }
            SaveTask => self.save_task()?,
            ScheduleTask(id) => self.schedule_task(id)?,
            Reminder(on) => {
                self.options.reminders = on;
                self.preferences()?;
                self.check_reminders();
            }
            CalendarReminder(id, enabled) => {
                if !self.owners.contains_key(&id) {
                    return Err("This calendar is no longer connected.");
                }
                let mut next = self.options.clone();
                if enabled {
                    next.reminder_calendars.insert(id);
                } else {
                    next.reminder_calendars.remove(&id);
                }
                self.profile.put("windows.json", &next)?;
                self.options = next;
                self.check_reminders();
            }
            Dismiss(key, minutes) => {
                let mut updated = self.reminders.clone();
                let cutoff = (Utc::now() - Span::days(3)).timestamp();
                updated.retain(|k, _| {
                    k.rsplit_once('-')
                        .and_then(|(_, t)| t.parse::<i64>().ok())
                        .is_some_and(|t| t > cutoff)
                });
                updated.insert(
                    key,
                    if minutes == 0 {
                        -1
                    } else {
                        Utc::now().timestamp() + minutes * 60
                    },
                );
                self.profile.put("reminders.json", &updated)?;
                self.reminders = updated;
                self.check_reminders();
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
