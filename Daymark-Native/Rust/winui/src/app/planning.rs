use super::*;
use chrono::NaiveDateTime as Time;
use daymark_calendar::planning::{Slot, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TaskView {
    #[default]
    Open,
    Today,
    Overdue,
    Important,
    Upcoming,
    Unscheduled,
    NoDate,
    Done,
    All,
}
impl TaskView {
    pub const ALL: [Self; 9] = [
        Self::Open,
        Self::Today,
        Self::Overdue,
        Self::Important,
        Self::Upcoming,
        Self::Unscheduled,
        Self::NoDate,
        Self::Done,
        Self::All,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Today => "Today",
            Self::Overdue => "Overdue",
            Self::Important => "Important",
            Self::Upcoming => "Next 7 days",
            Self::Unscheduled => "No time block",
            Self::NoDate => "No due date",
            Self::Done => "Completed",
            Self::All => "All tasks",
        }
    }
    pub fn matches(self, t: &Task, today: Date) -> bool {
        if t.is_completed {
            return matches!(self, Self::Done | Self::All);
        }
        match self {
            Self::Open | Self::All => true,
            Self::Done => false,
            Self::Today => t.due_date == Some(today),
            Self::Overdue => t.due_date.is_some_and(|d| d < today),
            Self::Upcoming => t
                .due_date
                .is_some_and(|d| d >= today && d < today + Span::days(7)),
            Self::Important => t.is_important,
            Self::Unscheduled => t.scheduled_event_id.is_none(),
            Self::NoDate => t.due_date.is_none(),
        }
    }
}
#[derive(Default)]
pub struct Tasks {
    pub text: String,
    pub view: TaskView,
    pub list: Option<String>,
    pub estimate: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Hours {
    pub from: String,
    pub until: String,
    pub weekend: bool,
    pub all_day_busy: bool,
}
impl Default for Hours {
    fn default() -> Self {
        Self {
            from: "09:00".into(),
            until: "17:00".into(),
            weekend: false,
            all_day_busy: true,
        }
    }
}
#[derive(Default)]
pub struct Planner {
    pub task: Option<Uuid>,
    pub first: String,
    pub length: String,
    pub hours: Hours,
    pub excluded: HashSet<String>,
    pub ready: bool,
    pub slots: Vec<Slot>,
    pub stale: bool,
    pub advanced: bool,
    pub back: Option<Page>,
}

#[derive(Clone)]
pub enum Request {
    Text(String),
    View(usize),
    List(Option<String>),
    Assign(String),
    Estimate(String),
    Show(bool),
    AgendaList(Option<String>),
    Find(Option<Uuid>),
    From(String),
    Length(String),
    Start(String),
    End(String),
    Weekend(bool),
    AllDay(bool),
    Choose(String, bool),
    Search,
    Book(Time),
    More(bool),
    CheckConflicts,
    Duplicate,
    Block(Uuid),
    Remember,
}

fn minute(s: &str, end: bool) -> Check<u16> {
    if end && s.trim() == "24:00" {
        return Ok(1440);
    }
    let t = daymark_calendar::quick::time(s)?;
    if t.second() != 0 || t.nanosecond() != 0 {
        return Err("Enter the hour and minute only.");
    }
    Ok((t.hour() * 60 + t.minute()) as u16)
}
pub(super) fn work_range(h: &Hours) -> Check<(u16, u16)> {
    let from = minute(&h.from, false)?;
    let until = minute(&h.until, true)?;
    if from >= until {
        return Err("Choose an end time after the start of your working day.");
    }
    Ok((from, until))
}
pub fn estimate(s: &str) -> Check<Option<u16>> {
    if s.trim().is_empty() {
        return Ok(None);
    }
    s.trim()
        .parse::<u16>()
        .ok()
        .filter(|n| (5..=1440).contains(n))
        .map(Some)
        .ok_or("Enter 5 to 1,440 minutes, or leave the estimate blank.")
}
pub fn list_name(s: &str) -> &str {
    if s.is_empty() { "Inbox" } else { s }
}
fn canonical_list(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.eq_ignore_ascii_case("inbox") {
        String::new()
    } else {
        trimmed.to_string()
    }
}
impl Planner {
    fn window(&self, display: Tz) -> Check<Window> {
        let (start_minute, end_minute) = work_range(&self.hours)?;
        let first = self
            .first
            .parse::<Date>()
            .map_err(|_| "Choose a start date.")?;
        let length = estimate(&self.length)?.ok_or("Enter the time you need, in minutes.")?;
        Ok(Window {
            first,
            days: 7,
            start_minute,
            end_minute,
            length,
            weekends: self.hours.weekend,
            all_day_busy: self.hours.all_day_busy,
            display,
        })
    }
    pub(super) fn reset_results(&mut self) {
        self.ready = false;
        self.slots.clear();
        self.stale = false;
    }
}
impl Daymark {
    pub fn task_lists(&self) -> Vec<String> {
        let mut names = vec![String::new()];
        names.extend(
            self.library
                .doc
                .tasks
                .iter()
                .map(|t| t.list.clone())
                .filter(|s| !s.is_empty()),
        );
        names.sort_unstable();
        names.dedup();
        names
    }
    pub fn due_on(&self, d: Date) -> impl Iterator<Item = &Task> {
        self.library.doc.tasks.iter().filter(move |t| {
            self.options.show_tasks
                && !t.is_completed
                && t.due_date == Some(d)
                && self
                    .options
                    .task_list
                    .as_ref()
                    .is_none_or(|list| list == &t.list)
        })
    }
    pub fn visible_tasks(&self) -> Vec<&Task> {
        let needle = self.tasks.text.trim().to_lowercase();
        let mut tasks: Vec<_> = self
            .library
            .doc
            .tasks
            .iter()
            .filter(|t| {
                self.tasks.list.as_ref().is_none_or(|list| list == &t.list)
                    && self.tasks.view.matches(t, self.now.date_naive())
                    && (needle.is_empty()
                        || t.title.to_lowercase().contains(&needle)
                        || t.notes.to_lowercase().contains(&needle))
            })
            .collect();
        tasks.sort_by_key(|t| {
            (
                t.is_completed,
                t.due_date.is_none(),
                t.due_date,
                !t.is_important,
            )
        });
        tasks
    }
    fn task_for_block(&self, id: Uuid) -> Check<&Task> {
        let t = self
            .library
            .doc
            .tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or("This task is no longer available.")?;
        if t.is_completed || t.scheduled_event_id.is_some() {
            return Err("This task is completed or already scheduled.");
        }
        Ok(t)
    }
    pub(super) fn schedule_task(&mut self, id: Uuid) -> Check<()> {
        let t = self.task_for_block(id)?;
        let date = t.due_date.unwrap_or(self.date);
        let length = t
            .estimate_minutes
            .map(i64::from)
            .unwrap_or(self.options.duration);
        self.draft_at(Some(id), date, 540, length)
    }
    fn draft_at(&mut self, task: Option<Uuid>, date: Date, minute: u32, length: i64) -> Check<()> {
        let mut draft = Draft::new(date, minute, length, self.display, &self.default_calendar());
        if let Some(id) = task {
            let t = self.task_for_block(id)?;
            draft.event.title = t.title.clone();
            draft.event.notes = t.notes.clone();
        }
        draft.reminder = self
            .options
            .default_reminder
            .map(|n| n.to_string())
            .unwrap_or_default();
        self.block = task;
        self.draft = draft;
        self.navigate(Page::Edit);
        Ok(())
    }
    fn available(&mut self) -> Check<()> {
        self.plan.reset_results();
        let window = self.plan.window(self.display)?;
        if self
            .calendars
            .iter()
            .all(|c| self.plan.excluded.contains(&c.id))
        {
            return Err("Choose at least one calendar to check.");
        }
        for account in &self.accounts {
            if !account
                .calendars()
                .any(|c| !self.plan.excluded.contains(&c.id))
            {
                continue;
            }
            if !window.covered_by(account.start, account.end) {
                return Err(
                    "A chosen calendar has no download covering this entire week. Change the date or exclude it in Options.",
                );
            }
            self.plan.stale |= self.issues.contains_key(&account.id)
                || Utc::now() - account.refreshed > Span::minutes(30);
        }
        self.plan.slots = window.find(self.all_events(), &self.plan.excluded, Utc::now())?;
        self.plan.ready = true;
        Ok(())
    }
    fn check_conflicts(&mut self) -> Check<()> {
        let event = self.draft.build()?;
        let entries = daymark_calendar::planning::conflicts(
            &event,
            self.all_events(),
            self.display,
            &self.options.hidden,
        )?;
        let scope = if event.recurrence.is_some() {
            "First occurrence"
        } else {
            "This appointment"
        };
        let overlaps = entries.len();
        let message = if let Some(other) = entries.first() {
            let extra = if overlaps > 1 {
                format!(" and {} more", overlaps - 1)
            } else {
                String::new()
            };
            format!(
                "{scope} overlaps with “{}”{extra}. You can still save.",
                other.title
            )
        } else if event.show_as_free {
            "This event is marked as free.".into()
        } else {
            format!("{scope} has no conflicts in visible local and downloaded events.")
        };
        self.info(message);
        Ok(())
    }
    fn duplicate(&mut self) -> Check<()> {
        let mut e = self.current.clone().ok_or("Select an event first.")?;
        if e.calendar_id.starts_with("remote-") {
            return Err("Connected calendars are read-only.");
        }
        e.id = Uuid::new_v4();
        e.series_id = None;
        e.original_start = None;
        e.recurrence = None;
        self.block = None;
        self.draft = Draft::from(e);
        self.navigate(Page::Edit);
        self.info("Review the date and time before saving your copy.");
        Ok(())
    }
    pub(super) fn planning(&mut self, request: Request) -> Check<()> {
        use Request::*;
        if !matches!(request, Search | More(_) | Book(_) | Remember) {
            self.plan.reset_results();
        }
        self.notice.clear();
        self.failed = false;
        match request {
            Text(s) => self.tasks.text = s,
            View(i) => self.tasks.view = TaskView::ALL.get(i).copied().unwrap_or_default(),
            List(name) => self.tasks.list = name,
            Assign(s) => self.task.list = s,
            Estimate(s) => self.tasks.estimate = s,
            Show(on) => {
                self.options.show_tasks = on;
                self.options.active = None;
                self.preferences()?;
            }
            AgendaList(name) => {
                self.options.task_list = name;
                self.options.active = None;
                self.preferences()?;
            }
            Block(id) => {
                let event = self
                    .library
                    .doc
                    .events
                    .iter()
                    .find(|e| e.id == id)
                    .cloned()
                    .ok_or("This time block is unavailable.")?;
                self.open_details(event);
            }
            CheckConflicts => self.check_conflicts()?,
            Duplicate => self.duplicate()?,
            Find(task) => {
                let length = task
                    .map(|id| self.task_for_block(id))
                    .transpose()?
                    .and_then(|t| t.estimate_minutes)
                    .map(i64::from)
                    .unwrap_or(self.options.duration);
                let first = if task.is_some() {
                    today(self.display)
                } else {
                    self.date.max(today(self.display))
                };
                self.plan = Planner {
                    task,
                    first: first.to_string(),
                    length: length.to_string(),
                    hours: self.options.hours.clone(),
                    excluded: self.options.hidden.clone(),
                    back: Some(self.page),
                    ..Default::default()
                };
                self.navigate(Page::Plan);
                self.available()?;
            }
            From(date) => self.plan.first = date,
            Length(n) => self.plan.length = n,
            Start(t) => self.plan.hours.from = t,
            End(t) => self.plan.hours.until = t,
            Weekend(on) => self.plan.hours.weekend = on,
            AllDay(on) => self.plan.hours.all_day_busy = on,
            More(on) => self.plan.advanced = on,
            Choose(id, include) => {
                if include {
                    self.plan.excluded.remove(&id);
                } else {
                    self.plan.excluded.insert(id);
                }
            }
            Search => self.available()?,
            Remember => {
                work_range(&self.plan.hours)?;
                self.options.hours = self.plan.hours.clone();
                self.preferences()?;
                self.info("Saved these working hours and day preferences.");
            }
            Book(at) => {
                if !self.plan.ready || !self.plan.slots.iter().any(|s| s.start == at) {
                    return Err("Run Find time again to update suggestions.");
                }
                self.available()?;
                if !self.plan.slots.iter().any(|s| s.start == at) {
                    return Err("That time is no longer free. Choose another suggestion.");
                }
                let length = self.plan.window(self.display)?.length;
                self.draft_at(
                    self.plan.task,
                    at.date(),
                    at.time().num_seconds_from_midnight() / 60,
                    i64::from(length),
                )?;
            }
        }
        Ok(())
    }
    pub(super) fn task_metadata(&self, item: &mut Task) -> Check<()> {
        item.estimate_minutes = estimate(&self.tasks.estimate)?;
        item.list = canonical_list(&item.list);
        let folded = item.list.to_lowercase();
        if let Some(t) = self
            .library
            .doc
            .tasks
            .iter()
            .find(|t| t.list.to_lowercase() == folded)
        {
            item.list = t.list.clone();
        }
        Ok(())
    }
}
