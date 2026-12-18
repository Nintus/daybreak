//! Run through the real message loop on a disposable profile. The sample
//! transport and import previews have no access to a real provider or profile.
use super::*;
use crate::tray;
use migration::{ImportState, Request};

impl Daymark {
    pub(super) fn run_test(&mut self, step: usize, ctx: &ComponentContext<Self>) {
        if !self.checking || !self.profile.demo || self.benchmark.is_some() {
            return;
        }
        let result = self.verify_step(step, ctx);
        match result {
            Ok(Some((delay, next))) => {
                self.smoke =
                    Some(ctx.set_timeout(Duration::from_millis(delay), Message::Smoke(next)))
            }
            Ok(None) => {
                let _ = std::fs::write(self.profile.root.join("completed"), b"OK");
                self.quit_after_check(ctx);
            }
            Err(error) => {
                eprintln!(
                    "Window check failed at step {step} ({:?}). {error}",
                    self.page
                );
                self.quit_after_check(ctx);
            }
        }
    }
    fn verify_step(
        &mut self,
        step: usize,
        ctx: &ComponentContext<Self>,
    ) -> Check<Option<(u64, usize)>> {
        if self.failed {
            eprintln!("{}", self.notice);
            return Err("The app reported a failure.");
        }
        // WinUI's first layout, the dispatcher and async operations can take
        // different numbers of frames on a cold start. Wait for actual
        // completion with a bounded timeout, without advancing the test.
        let waiting = if step == 0 && !self.hooked {
            Some("The close handler was not installed.")
        } else if self.timeline_is_open() && !self.scrolled {
            Some("The timeline did not reach its requested offset.")
        } else if self.job.is_some() {
            Some("The sample account worker did not finish.")
        } else if self.transfer.busy.is_some() {
            Some("The sample import worker did not finish.")
        } else {
            None
        };
        if let Some(error) = waiting {
            self.check_waits += 1;
            if self.check_waits > 80 {
                return Err(error);
            }
            return Ok(Some((100, step)));
        }
        self.check_waits = 0;
        let messages = [
            Message::Page(Page::Welcome),
            Message::Start(Page::Calendar),
            Message::FirstDay(6),
            Message::Mode(Mode::Year),
            Message::Days(4),
            Message::Mode(Mode::Multi),
            Message::Secondary(if self.display == chrono_tz::Asia::Tokyo {
                "UTC".into()
            } else {
                "Asia/Tokyo".into()
            }),
            Message::ApplyZone,
            Message::Mode(Mode::WorkWeek),
            Message::Mode(Mode::Week),
            Message::Secondary(String::new()),
            Message::ApplyZone,
            Message::FirstDay(0),
            Message::Step(1),
            Message::Step(-1),
            Message::Mode(Mode::Month),
            Message::MonthOverview(true),
            Message::Step(1),
            Message::Step(-1),
            Message::MonthOverview(false),
            Message::Mode(Mode::Day),
            Message::Mode(Mode::Agenda),
            Message::Page(Page::Accounts),
            Message::Page(Page::Setup(Provider::Google)),
            Message::Page(Page::Setup(Provider::Microsoft)),
            Message::Page(Page::Settings),
            Message::Theme(Theme::Horizon),
            Message::Theme(Theme::Oled),
            Message::Theme(Theme::Custom),
            Message::Mode(Mode::Week),
            Message::New(self.date, 630),
            Message::Page(Page::Calendar),
            Message::Search("Design".into()),
            self.results.first().map_or(Message::ResetNotice, |e| {
                Message::Show(EventKey::new(e, true), EventAction::Open)
            }),
            Message::Page(Page::Tasks),
            Message::Page(Page::Calendars),
            Message::Page(Page::Backup),
            Message::Page(Page::Calendar),
            Message::Page(Page::Migration),
            Message::Import(Request::Scan),
        ];
        if step == 0 && self.options.close != CloseMode::Ask {
            return Err("The initial close behavior was not Ask.");
        }
        if let Some(msg) = messages.get(step) {
            self.update(msg.clone(), ctx);
            if let Message::MonthOverview(value) = msg
                && (self.options.month_overview != *value
                    || self.profile.get::<Options>("windows.json")?.month_overview != *value)
            {
                return Err("Month view preference was not saved.");
            }
            return Ok(Some((
                if self.timeline_is_open() { 520 } else { 145 },
                step + 1,
            )));
        }
        let next = match step - messages.len() {
            0 => {
                if self
                    .current
                    .as_ref()
                    .is_none_or(|event| event.title != "Design review")
                    || self.page != Page::Migration
                    || self
                        .transfer
                        .found
                        .as_ref()
                        .is_none_or(|f| f.people.len() != 2)
                    || self.transfer.any()
                {
                    return Err("The import preview or earlier event selection was missing.");
                }
                Message::Import(Request::Login(0, true))
            }
            1 => Message::Import(Request::File(0, true)),
            2 => Message::Import(Request::Length(1)),
            3 => Message::Import(Request::Review),
            4 => {
                if self.page != Page::Confirm
                    || self.profile.vault().exists()
                    || self.library.doc.events.len() != 12
                    || self.options.duration != 60
                {
                    return Err("Import wrote data before confirmation or missed review.");
                }
                Message::Yes
            }
            5 => {
                let saved = ImportState::load(&self.profile);
                if self.page != Page::Accounts
                    || saved.logins.len() != 1
                    || self.library.doc.events.len() != 13
                    || self.options.duration != 45
                {
                    return Err("The import failed to save all selections.");
                }
                Message::Import(Request::Use(saved.logins[0].clone(), Provider::Google))
            }
            6 => {
                if !self.transfer.logins.is_empty() || self.accounts.len() != 1 {
                    return Err("The account suggestion did not resolve.");
                }
                Message::Connect(Provider::Microsoft)
            }
            7 => {
                if self.accounts.len() != 2 || self.accounts.iter().any(|a| a.events.len() != 1) {
                    return Err("Expected two offline providers.");
                }
                Message::Choose(self.accounts[0].id)
            }
            8 => Message::SwitchSource("community".into(), true),
            9 => Message::SaveSelection,
            10 => {
                if self.accounts[0].events.len() != 2 {
                    return Err("Additional calendar did not appear.");
                }
                self.update(Message::Automatic(true), ctx);
                self.update(Message::RefreshAll, ctx);
                if self.queue.len() != 1 || self.activity.batch.is_none() {
                    return Err("Sync all did not queue the other provider.");
                }
                self.update(Message::Automatic(false), ctx);
                if self.queue.len() != 1
                    || self
                        .job
                        .as_ref()
                        .is_none_or(|j| j.cancel.load(Ordering::Acquire))
                {
                    return Err("Disabling automatic refresh interrupted a manual batch.");
                }
                Message::ResetNotice
            }
            11 => {
                if self.activity.batch.is_some() || self.activity.changes.len() != 2 {
                    return Err("Manual sync did not finish for both providers.");
                }
                let (saved, broken, error) = accounts::load(&self.profile);
                if error
                    || !broken.is_empty()
                    || saved.len() != 2
                    || saved.iter().map(|a| a.events.len()).sum::<usize>() != 3
                {
                    return Err("Offline cache could not be reopened.");
                }
                Message::Undo(false)
            }
            12 => {
                if self.library.doc.events.len() != 12 || self.accounts.len() != 2 || !self.scrolled
                {
                    return Err("Undo or timeline failure.");
                }
                if !self.options.reminder_calendars.is_empty() {
                    return Err("Connected reminders must start off.");
                }
                Message::Page(Page::Reminders)
            }
            13 => Message::CalendarReminder(self.accounts[1].events[0].calendar_id.clone(), true),
            14 => {
                if self
                    .profile
                    .get::<Options>("windows.json")?
                    .reminder_calendars
                    .len()
                    != 1
                {
                    return Err("The reminder selection was not saved.");
                }
                Message::CalendarReminder(self.accounts[1].events[0].calendar_id.clone(), false)
            }
            15 => Message::Page(Page::Tasks),
            16 => Message::NewTask,
            17 => Message::TaskTitle("Book studio".into()),
            18 => Message::Plan(planning::Request::Assign("Production".into())),
            19 => Message::Plan(planning::Request::Estimate("35".into())),
            20 => Message::TaskDate(self.date.to_string()),
            21 => Message::SaveTask,
            22 => {
                if self.page != Page::Tasks || self.library.doc.tasks.len() != 2 {
                    return Err("The new task wasn’t saved.");
                }
                let t = &self.library.doc.tasks[1];
                if t.list != "Production" || t.estimate_minutes != Some(35) {
                    return Err("The named list or estimate didn’t survive.");
                }
                Message::Plan(planning::Request::Find(Some(t.id)))
            }
            23 => Message::Plan(planning::Request::More(true)),
            24 => {
                if self.plan.length != "35" || self.plan.slots.is_empty() {
                    return Err("No valid time suggestion for the task.");
                }
                Message::Plan(planning::Request::Book(self.plan.slots[0].start))
            }
            25 => {
                if self.page != Page::Edit
                    || self.block != Some(self.library.doc.tasks[1].id)
                    || self.library.doc.events.len() != 12
                {
                    return Err("Time block skipped review.");
                }
                Message::Plan(planning::Request::CheckConflicts)
            }
            26 => Message::SaveEvent,
            27 => {
                let task = &self.library.doc.tasks[1];
                let block = self
                    .library
                    .doc
                    .events
                    .iter()
                    .find(|e| Some(e.id) == task.scheduled_event_id)
                    .ok_or("Task has no saved time block.")?;
                if block.end - block.start != Span::minutes(35) {
                    return Err("Task time block length changed.");
                }
                Message::Undo(false)
            }
            28 => {
                if self.library.doc.tasks[1].scheduled_event_id.is_some() {
                    return Err("Undo lost the task link.");
                }
                Message::Page(Page::Calendars)
            }
            29 => Message::Plan(planning::Request::AgendaList(Some("Production".into()))),
            30 => Message::SetName("Studio".into()),
            31 => Message::SaveSet,
            32 => Message::ActivateSet(None),
            33 => Message::ActivateSet(Some(0)),
            34 => {
                if self.options.task_list.as_deref() != Some("Production") {
                    return Err("The active set lost its task list.");
                }
                Message::Page(Page::Calendar)
            }
            35 => {
                let mut draft = Document::default();
                draft.calendars[0].name = "Restored local".into();
                let options = Options {
                    theme: Theme::Glacier,
                    ..Options::default()
                };
                // Only the test harness writes this file. The UI follows the
                // actual import route after the native file chooser returns.
                let path = self.profile.root.join("incoming-profile.json");
                std::fs::write(&path, backup::Archive::encode(&draft, &options, true)?)
                    .map_err(|_| "Profile fixture write failed.")?;
                Message::FileSelected(FileKind::ReadProfile, Some(path))
            }
            36 => {
                if self.page != Page::Confirm
                    || self.library.doc.events.len() != 12
                    || self.accounts.len() != 2
                    || self.options.theme != Theme::Custom
                {
                    return Err("The profile restore changed data before review.");
                }
                Message::Yes
            }
            37 => {
                if self.options.theme != Theme::Glacier
                    || self.library.doc.calendars[0].name != "Restored local"
                    || self.accounts.len() != 2
                    || self.options.sync
                {
                    return Err(
                        "The local profile restore changed a connected account or skipped preferences.",
                    );
                }
                Message::Undo(false)
            }
            38 => {
                if self.options.theme != Theme::Custom
                    || self.options.task_list.as_deref() != Some("Production")
                    || self.library.doc.events.len() != 12
                    || self.accounts.len() != 2
                {
                    return Err("Profile undo didn’t restore the event and set state.");
                }
                let selected = self
                    .events
                    .iter()
                    .find(|e| e.title == "Design review")
                    .ok_or("Missing sample event after undo.")?;
                Message::Show(EventKey::new(selected, false), EventAction::Move)
            }
            39 => {
                if self.page != Page::Move || self.move_clock != "11:00" {
                    return Err("The event menu opened the wrong appointment.");
                }
                Message::Page(Page::Calendar)
            }
            40 => {
                if self.activity.changes.len() != 2
                    || self
                        .activity
                        .changes
                        .values()
                        .any(|s| s.updated != 1 || s.added != 0 || s.removed != 0)
                {
                    return Err("The activity log didn’t count the moved appointments.");
                }
                Message::Page(Page::Diagnostics)
            }
            41 => {
                let preview = &self.activity.preview;
                if !preview.contains("Google")
                    || !preview.contains("Microsoft")
                    || !preview.contains("1 updated")
                    || [
                        "@",
                        "Piano lesson",
                        "Sprint planning",
                        "Studio",
                        "https://",
                        "example.test",
                    ]
                    .iter()
                    .any(|s| preview.contains(s))
                    || self
                        .accounts
                        .iter()
                        .any(|a| preview.contains(&a.id.to_string()) || preview.contains(&a.label))
                {
                    return Err(
                        "The diagnostic report included private fields or missed a connection.",
                    );
                }
                let path = self.profile.root.with_extension("report.txt");
                // A visible report is frozen while other operations finish.
                self.activity.changes.clear();
                Message::FileSelected(FileKind::Report, Some(path))
            }
            42 => {
                let path = self.profile.root.with_extension("report.txt");
                let saved = std::fs::read_to_string(&path)
                    .map_err(|_| "Couldn’t reopen the diagnostic report.")?;
                std::fs::remove_file(&path).map_err(|_| "Couldn’t remove the sample report.")?;
                if saved != self.activity.preview {
                    return Err("The diagnostic report changed after review.");
                }
                Message::Page(Page::Calendar)
            }
            43 => Message::DraftRange(selection::Interval {
                day: self.date,
                start: 1125,
                end: 1200,
            }),
            44 => {
                if self.page != Page::Edit
                    || self.draft.start_at != "18:45"
                    || self.draft.end_at != "20:00"
                    || self.library.doc.events.len() != 12
                {
                    return Err("Dragging a new time range must open a draft without saving.");
                }
                Message::Set(Field::Title, "Weekly drawing".into())
            }
            45 => Message::Set(Field::Repeat, "2".into()),
            46 => Message::Set(Field::Count, "3".into()),
            47 => Message::SaveEvent,
            48 => {
                let event = self
                    .projected
                    .iter()
                    .find(|e| e.title == "Weekly drawing")
                    .ok_or("Missing first occurrence.")?;
                if event.series_id.is_none() {
                    return Err("The reviewed series did not repeat.");
                }
                Message::DropAt(Target {
                    id: event.id,
                    original: event.start,
                    start: event.start + Span::days(1),
                    handle: Handle::Move,
                })
            }
            49 => {
                if self.library.doc.events.len() != 14
                    || self
                        .events
                        .iter()
                        .filter(|e| e.title == "Weekly drawing")
                        .count()
                        != 1
                {
                    return Err("Moving an occurrence should create exactly one exception.");
                }
                Message::Step(1)
            }
            50 => {
                let event = self
                    .projected
                    .iter()
                    .find(|e| e.title == "Weekly drawing")
                    .ok_or("Moving the first instance lost the second one.")?;
                if event.start.date() != self.date - Span::days(1) {
                    return Err("Moving an occurrence changed the entire series.");
                }
                Message::Step(-1)
            }
            51 => Message::Undo(false),
            52 => {
                if self.library.doc.events.len() != 13 {
                    return Err("Undo left the occurrence override behind.");
                }
                Message::Undo(false)
            }
            53 => {
                if self.library.doc.events.len() != 12 {
                    return Err("Undo did not remove the new series.");
                }
                Message::Close
            }
            54 => {
                if self.prompt != Some(Prompt::Choose) {
                    return Err("Closing should ask first.");
                }
                Message::Answer(ContentDialogResult::Primary)
            }
            55 => {
                if !tray::hidden()
                    || self.profile.get::<Options>("windows.json")?.close != CloseMode::Tray
                {
                    return Err("Tray choice was not remembered.");
                }
                let start = (Utc::now() + Span::minutes(4)).naive_utc();
                let mut appointment = Event::new(
                    "Local reminder check",
                    start,
                    start + Span::minutes(45),
                    "personal",
                );
                appointment.reminder_minutes = Some(5);
                appointment.anchor(Some(chrono_tz::UTC), false, false)?;
                let mut doc = (*self.library.doc).clone();
                doc.events.push(appointment);
                self.library.save(doc)?;
                self.check_reminders();
                self.check_reminders();
                if self.due.len() != 1 || self.check_alerts != 1 {
                    return Err("Hidden reminder did not dispatch exactly once.");
                }
                Message::Dismiss(self.due[0].0.clone(), 5)
            }
            56 => {
                if !self.due.is_empty() || self.next_reminder.is_none() || !tray::hidden() {
                    return Err("Hidden snooze was not scheduled.");
                }
                tray::show();
                Message::Page(Page::Calendar)
            }
            _ => {
                if tray::hidden() || self.failed || self.page != Page::Calendar {
                    return Err("Could not restore the app.");
                }
                return Ok(None);
            }
        };
        self.update(next, ctx);
        Ok(Some((
            if self.timeline_is_open() { 520 } else { 160 },
            step + 1,
        )))
    }
}
