use crate::{
    accounts::{self, Action, Outcome, Selection},
    demo,
    editor::{Draft, Field},
    platform::{self, FileKind},
    store::{Library, Profile},
    theme::{Palette, Theme},
    ui,
};
use chrono::{
    DateTime as Instant, Datelike, Duration as Span, Months, NaiveDate as Date, NaiveTime,
    Timelike, Utc,
};
use chrono_tz::Tz;
use daymark_calendar::{
    model::{self, Calendar, Check, Document, Event, Task},
    oauth::Registration,
    sync::{Account, Problem, Provider, Source},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;
use windows_reactor::*;

pub mod activity;
pub mod backup;
mod benchmark;
mod closing;
mod connections;
pub mod filters;
mod local;
pub mod migration;
mod movement;
pub mod navigation;
pub mod planning;
pub mod selection;
mod smoke;
pub use closing::{CloseMode, Prompt};
pub use movement::{Drag, EventAction, EventKey, Geometry, Handle, Target};

#[derive(Clone, PartialEq, Eq)]
pub struct Boot {
    recovery: Option<&'static str>,
    profile: Profile,
    check: bool,
    document: Arc<Document>,
    benchmark: Option<std::time::Instant>,
}
impl Boot {
    pub fn load(profile: &Profile, check: bool, measure: bool) -> Check<Self> {
        if measure {
            let d = benchmark::fixture(today(device_zone()))?;
            crate::store::replace(&profile.root.join("calendar.json"), &d.backup()?)
                .map_err(|_| "Couldn’t save the benchmark fixture.")?;
        }
        let benchmark = measure.then(std::time::Instant::now);
        let (document, recovery) = match Library::load(profile, || {
            if profile.demo {
                demo::calendar(today(device_zone()))
            } else {
                Document::default()
            }
        }) {
            Ok(d) => (d, None),
            Err(e) if !check => (Arc::new(Document::default()), Some(e)),
            Err(e) => return Err(e),
        };
        Ok(Self {
            profile: profile.clone(),
            check,
            document,
            benchmark,
            recovery,
        })
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Day,
    #[default]
    Week,
    WorkWeek,
    Multi,
    Month,
    Year,
    Agenda,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Welcome,
    Recovery,
    Calendar,
    Plan,
    Accounts,
    Diagnostics,
    Setup(Provider),
    Choose(Uuid),
    Settings,
    Details,
    Move,
    Edit,
    Tasks,
    Calendars,
    Backup,
    Export,
    Migration,
    Search,
    Confirm,
    Jump,
    Quick,
    TaskEdit,
    Reminders,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Set {
    pub name: String,
    pub visible: HashSet<String>,
    pub default: String,
    pub show_tasks: bool,
    pub task_list: Option<String>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Options {
    pub theme: Theme,
    pub accent: u32,
    pub custom_dark: bool,
    pub mode: Mode,
    pub hidden: HashSet<String>,
    pub sync: bool,
    pub metered: bool,
    pub collapsed: bool,
    pub zone: String,
    pub month_overview: bool,
    pub first_day: u8,
    pub multi_days: u8,
    pub second_zone: String,
    pub hours: planning::Hours,
    pub default_reminder: Option<i32>,
    pub show_tasks: bool,
    pub task_list: Option<String>,
    pub sets: Vec<Set>,
    pub active: Option<usize>,
    pub calendar: String,
    pub duration: i64,
    pub close: CloseMode,
    pub twenty_four: bool,
    pub reminder_calendars: HashSet<String>,
    pub reminders: bool,
    pub reduced: bool,
    pub hour_height: u32,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            month_overview: false,
            first_day: 0,
            multi_days: 3,
            second_zone: String::new(),
            theme: Theme::Paper,
            accent: 0x3563ba,
            custom_dark: false,
            mode: Mode::Week,
            hidden: HashSet::new(),
            sync: true,
            metered: false,
            collapsed: false,
            zone: String::new(),
            hours: Default::default(),
            show_tasks: true,
            task_list: None,
            default_reminder: None,
            sets: vec![],
            active: None,
            calendar: "personal".into(),
            duration: 60,
            twenty_four: false,
            close: CloseMode::Ask,
            reminder_calendars: HashSet::new(),
            reminders: true,
            reduced: false,
            hour_height: 60,
        }
    }
}
#[derive(Clone)]
pub enum Confirm {
    Registration(Provider, Arc<Registration>),
    Profile(Arc<backup::Archive>),
    Recover(Arc<Document>),
    ApplyImport(Arc<migration::Review>),
    ForgetLogin(daymark_calendar::migration::Identity),
    Disconnect(Uuid),
    ForgetApp(Provider),
    Delete(bool),
    Reset,
    Restore(Arc<Document>),
    Import(Arc<Document>, usize),
    DeleteTask(Uuid),
    DeleteSet(usize),
    DeleteCalendar(String),
}
#[derive(Clone)]
pub enum Message {
    IncludePreferences(bool),
    Start(Page),
    RetryFile,
    LastGood,
    Tick,
    Resize(WindowSize),
    Place(WindowPlacement),
    SavePlace,
    TimelineReady,
    Scroll(u8),
    Scrolled(u8, bool),
    Scheme(ColorScheme),
    Page(Page),
    Close,
    Quit,
    Hooked(bool),
    Answer(ContentDialogResult),
    CloseSetting(CloseMode),
    Restored(bool),
    Smoke(usize),
    Benchmark(benchmark::Step),
    FocusSearch,
    RangePreview(Option<selection::Interval>),
    DraftRange(selection::Interval),
    Preview(Option<Target>),
    Pick(Target),
    DropAt(Target),
    Move,
    MoveDate(String),
    MoveClock(String),
    MoveLate(bool),
    Offset(i64),
    ApplyMove,
    Mode(Mode),
    MonthOverview(bool),
    OpenMonth(Date),
    FirstDay(u8),
    Days(u8),
    Secondary(String),
    Today,
    Step(i32),
    Select(Date, bool),
    ScheduleDay(Date),
    New(Date, u32),
    Show(EventKey, EventAction),
    Theme(Theme),
    Custom(u32),
    Dark(bool),
    ToggleSidebar,
    CloseSidebar,
    Plan(planning::Request),
    DefaultReminder(Option<i32>),
    Filter(filters::Filter),
    ToggleCalendar(String, bool),
    Search(String),
    Zone(String),
    ApplyZone,
    Jump(String),
    Go,
    Automatic(bool),
    Metered(bool),
    Clock(bool),
    Reduced(bool),
    Duration(i64),
    Scale(u32),
    Client(String),
    Configure(Provider),
    Meeting(Uuid, daymark_calendar::sync::Destination),
    OpenLink(&'static str),
    Connect(Provider),
    Reconnect(Uuid),
    RefreshAll,
    Refresh(Uuid),
    Cancel,
    Progress(Uuid, String),
    SyncResult(Uuid, Option<Uuid>, Result<Arc<Outcome>, Problem>),
    Choose(Uuid),
    SwitchSource(String, bool),
    SaveSelection,
    Discover(Uuid),
    Import(migration::Request),
    File(FileKind),
    FileSelected(FileKind, Option<PathBuf>),
    Ask(Confirm),
    Yes,
    No,
    Undo(bool),
    Edit(bool),
    Set(Field, String),
    SaveEvent,
    Quick(String),
    ParseQuick,
    ChangeCalendar(usize),
    CalendarName(String),
    CalendarColor(usize),
    SaveCalendar,
    SetName(String),
    SaveSet,
    ActivateSet(Option<usize>),
    DefaultCalendar(usize),
    NewTask,
    EditTask(Uuid),
    TaskTitle(String),
    TaskDate(String),
    TaskNotes(String),
    TaskImportant(bool),
    TaskDone(Uuid, bool),
    SaveTask,
    ScheduleTask(Uuid),
    Reminder(bool),
    CalendarReminder(String, bool),
    Dismiss(String, i64),
    ResetNotice,
}

pub struct Job {
    started: std::time::Instant,
    provider: Provider,
    operation: activity::Operation,
    tag: Uuid,
    pub cancel: Arc<AtomicBool>,
    pub text: String,
    pub interactive: bool,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

pub struct Daymark {
    pub recovery: Option<&'static str>,
    pub available_backup: Option<Arc<Document>>,
    pub tasks: planning::Tasks,
    pub plan: planning::Planner,
    pub filters: filters::Filters,
    pub export: filters::Filters,
    pub total_hits: usize,
    pub transfer: migration::ImportState,
    pub prompt: Option<Prompt>,
    pub hooked: bool,
    pub profile: Profile,
    pub library: Library,
    pub options: Options,
    pub accounts: Vec<Arc<Account>>,
    pub registrations: accounts::Registrations,
    pub pending_sources: HashMap<Uuid, Vec<Source>>,
    pub broken: Vec<Uuid>,
    pub issues: HashMap<Uuid, daymark_calendar::sync::Failure>,
    pub activity: activity::Activity,
    pub paused: Option<&'static str>,
    queue: VecDeque<Action>,
    pub job: Option<Job>,
    pub sources: Vec<Source>,
    pub selected: Selection,
    pub client: String,
    pub display: Tz,
    pub date: Date,
    pub now: Instant<Tz>,
    pub mode: Mode,
    pub page: Page,
    pub previous: Page,
    pub scheme: ColorScheme,
    pub size: WindowSize,
    pub notice: String,
    pub failed: bool,
    pub owners: HashMap<String, Uuid>,
    pub calendars: Vec<Calendar>,
    pub events: Vec<Event>,
    pub projected: Vec<Event>,
    pub results: Vec<Event>,
    pub query: String,
    pub selection: selection::SelectionDrag,
    pub selecting: Option<selection::Interval>,
    pub drag: Drag,
    pub preview: Option<Target>,
    pub move_date: String,
    pub move_clock: String,
    pub move_late: bool,
    pub baseline: Option<Draft>,
    pub pending: Option<Box<Message>>,
    pub current: Option<Event>,
    pub draft: Draft,
    pub task: Task,
    pub task_date: String,
    pub block: Option<Uuid>,
    pub calendar_edit: Calendar,
    pub set_name: String,
    pub quick: String,
    pub zone_input: String,
    pub secondary_input: String,
    pub jump: String,
    pub(super) reminder_zone: Tz,
    pub(super) next_reminder: Option<Instant<Utc>>,
    pub confirm: Option<Confirm>,
    pub due: Vec<(String, Event)>,
    pub reminders: HashMap<String, i64>,
    pub viewport: std::rc::Rc<std::cell::Cell<f64>>,
    pub timeline: ElementRef<ScrollView>,
    pub search: ElementRef<TextBox>,
    pub entry: ElementRef<TextBox>,
    scroll: Option<ComponentTimer>,
    save_place: Option<ComponentTimer>,
    placement: Option<WindowPlacement>,
    pub scrolled: bool,
    pub include_preferences: bool,
    pub drawer: bool,
    compact_test: bool,
    pub(super) checking: bool,
    pub(super) check_alerts: usize,
    check_waits: u16,
    renders: std::cell::Cell<u64>,
    benchmark: Option<benchmark::Run>,
    timer: Option<ComponentTimer>,
    smoke: Option<ComponentTimer>,
    pub initial: WindowPlacement,
}
pub fn device_zone() -> Tz {
    iana_time_zone::get_timezone()
        .ok()
        .and_then(|s| daymark_calendar::zone(&s))
        .unwrap_or(chrono_tz::UTC)
}
pub fn today(z: Tz) -> Date {
    Utc::now().with_timezone(&z).date_naive()
}
impl Component for Daymark {
    type Input = Boot;
    type Message = Message;
    fn create(input: &Boot, ctx: &ComponentContext<Self>) -> Self {
        let profile = &input.profile;
        let preferences = profile.get::<Options>("windows.json");
        let mut warning = preferences.as_ref().err().copied().unwrap_or("");
        let mut options = preferences.unwrap_or_default();
        options.hour_height = options.hour_height.clamp(40, 100);
        options.first_day = options.first_day.min(6);
        options.multi_days = options.multi_days.clamp(2, 7);
        options.duration = options.duration.clamp(5, 1440);
        options.default_reminder = options
            .default_reminder
            .filter(|n| (0..=10_080).contains(n));
        options.active = options.active.filter(|i| *i < options.sets.len());
        let display = daymark_calendar::zone(&options.zone).unwrap_or_else(device_zone);
        let today = today(display);
        if input.benchmark.is_some() {
            options.mode = Mode::Month;
            options.month_overview = std::env::args().any(|s| s == "--overview");
        }
        let date = if profile.demo && input.benchmark.is_none() {
            demo::monday(today) + Span::days(2)
        } else {
            today
        };
        if options.mode == Mode::WorkWeek && date.weekday().num_days_from_monday() >= 5 {
            options.mode = Mode::Day;
        }
        let library = Library::new(profile, Arc::clone(&input.document));
        let (accounts, broken, issue) = accounts::load(profile);
        if issue || !broken.is_empty() {
            warning = "A protected account cache needs attention. See Accounts."
        }
        let issues = accounts
            .iter()
            .filter_map(|a| accounts::load_failure(profile, a).map(|f| (a.id, f)))
            .collect();
        let transfer = migration::ImportState::load(profile);
        if transfer.damaged {
            warning = "An imported sign-in list needs attention. See Accounts."
        }
        let reminders = profile.get("reminders.json").unwrap_or_default();
        let available_backup = if input.recovery.is_some() {
            Library::last_good(profile).ok()
        } else {
            None
        };
        let welcome = !profile.demo
            && !profile.root.join("started.json").is_file()
            && !profile.root.join("calendar.json").is_file()
            && accounts.is_empty()
            && broken.is_empty()
            && transfer.logins.is_empty();
        let page = if input.recovery.is_some() {
            Page::Recovery
        } else if welcome {
            Page::Welcome
        } else {
            Page::Calendar
        };
        let compact_test = profile.demo && std::env::args().any(|s| s == "--compact");
        let mut app = Self {
            registrations: accounts::Registrations::load(profile),
            include_preferences: true,
            drawer: false,
            compact_test,
            checking: input.check,
            check_waits: 0,
            check_alerts: 0,
            renders: std::cell::Cell::new(0),
            benchmark: input
                .benchmark
                .map(|start| benchmark::Run::new(start, date)),
            plan: Default::default(),
            tasks: Default::default(),
            filters: filters::Filters::new(date),
            export: filters::Filters::new(date),
            total_hits: 0,
            paused: None,
            recovery: input.recovery,
            available_backup,
            transfer,
            prompt: None,
            hooked: false,
            profile: profile.clone(),
            library,
            accounts,
            broken,
            pending_sources: Default::default(),
            issues,
            activity: Default::default(),
            queue: Default::default(),
            job: None,
            sources: vec![],
            selected: Selection::new(),
            client: String::new(),
            display,
            date,
            now: Utc::now().with_timezone(&display),
            mode: options.mode,
            page,
            previous: Page::Calendar,
            scheme: ColorScheme::Light,
            size: WindowSize {
                width: 1320.,
                height: 836.,
            },
            notice: warning.into(),
            failed: !warning.is_empty(),
            owners: HashMap::new(),
            calendars: vec![],
            events: vec![],
            projected: vec![],
            results: vec![],
            query: String::new(),
            selection: Default::default(),
            selecting: None,
            drag: Drag::default(),
            preview: None,
            move_date: String::new(),
            move_clock: String::new(),
            move_late: false,
            baseline: None,
            pending: None,
            current: None,
            draft: Draft::default(),
            task: Task::default(),
            task_date: String::new(),
            block: None,
            calendar_edit: Calendar::default(),
            set_name: String::new(),
            quick: String::new(),
            zone_input: options.zone.clone(),
            secondary_input: options.second_zone.clone(),
            jump: date.to_string(),
            reminder_zone: device_zone(),
            next_reminder: None,
            confirm: None,
            due: vec![],
            reminders,
            viewport: std::rc::Rc::new(std::cell::Cell::new(
                profile
                    .get::<Option<f64>>("timeline.json")
                    .ok()
                    .flatten()
                    .unwrap_or(7.5)
                    .clamp(0., 24.),
            )),
            timeline: ElementRef::new(),
            search: ElementRef::new(),
            entry: ElementRef::new(),
            timer: None,
            smoke: None,
            scroll: None,
            save_place: None,
            placement: None,
            scrolled: false,
            initial: profile
                .get::<platform::Bounds>("placement.json")
                .unwrap_or_default()
                .preview(compact_test),
            options,
        };
        if let Some(run) = &app.benchmark {
            app.options.reduced = run.reduced;
        }
        let sender = ctx.sender();
        let demo = profile.demo;
        if !ctx.run_window(move |h| Message::Hooked(crate::tray::install(h.as_raw(), sender, demo)))
        {
            app.error("The Windows close handler is unavailable. Closing the window will quit.");
        }
        app.reload();
        if profile.demo {
            app.options.sync = false;
        }
        app.check_reminders();
        app.arm(ctx);
        if app.benchmark.is_some() {
            let _ = ctx.run_window(|_| Message::Benchmark(benchmark::Step::Start));
        } else if input.check {
            app.smoke = Some(ctx.set_timeout(Duration::from_millis(100), Message::Smoke(0)));
        }
        if app.options.sync && app.recovery.is_none() {
            app.schedule(ctx, false);
        }
        app
    }
    fn update(&mut self, message: Message, ctx: &ComponentContext<Self>) {
        use Message::*;
        if self.recovery.is_some()
            && !matches!(
                message,
                RetryFile
                    | LastGood
                    | File(FileKind::ReadBackup | FileKind::ReadProfile)
                    | FileSelected(FileKind::ReadBackup | FileKind::ReadProfile, _)
                    | Yes
                    | No
                    | Page(crate::app::Page::Recovery)
                    | Resize(_)
                    | Place(_)
                    | SavePlace
                    | Scheme(_)
                    | Close
                    | Quit
                    | Hooked(_)
                    | Answer(_)
                    | Restored(_)
                    | ResetNotice
                    | Tick
            )
        {
            return;
        }
        if self.guard_navigation(&message) {
            return;
        }
        if self.drawer
            && matches!(
                message,
                Mode(_)
                    | Step(_)
                    | Today
                    | Search(_)
                    | Page(_)
                    | New(..)
                    | Show(..)
                    | Select(..)
                    | FocusSearch
            )
        {
            self.drawer = false;
        }
        let next_before = self.next_reminder;
        let result: Check<()> = match message {
            IncludePreferences(value) => {
                self.include_preferences = value;
                Ok(())
            }
            Start(page) => {
                self.navigate(page);
                Ok(())
            }
            RetryFile => self.recover(None),
            LastGood => {
                if let Some(backup) = self.available_backup.clone() {
                    self.ask(Confirm::Recover(backup));
                    Ok(())
                } else {
                    Err("There isn’t a usable previous save. Choose a local backup file.")
                }
            }
            Resize(size) => {
                if size.width >= 980. {
                    self.drawer = false;
                }
                self.size = size;
                Ok(())
            }
            Place(placement) => {
                self.placement = Some(placement);
                self.save_place =
                    Some(ctx.set_timeout(std::time::Duration::from_millis(550), SavePlace));
                Ok(())
            }
            SavePlace => self.persist_bounds(),
            TimelineReady => {
                self.scrolled = false;
                self.scroll =
                    Some(ctx.set_timeout(std::time::Duration::from_millis(45), Scroll(1)));
                Ok(())
            }
            Scroll(attempt) => {
                if self.timeline_is_open() {
                    let at = self.options.hour_height as f64 * self.viewport.get();
                    let sender = ctx.sender();
                    let requested =
                        self.timeline
                            .request_scroll_to(0., at, false, move |outcome| {
                                let settled = outcome.is_ok_and(|v| {
                                    v.viewport_height > 0.
                                        && v.extent_height > 0.
                                        && (v.vertical_offset
                                            - at.min((v.extent_height - v.viewport_height).max(0.)))
                                        .abs()
                                            < 2.
                                });
                                let _ = sender.send(Scrolled(attempt, settled));
                            });
                    if !requested {
                        let _ = ctx.sender().send(Scrolled(attempt, false));
                    }
                }
                Ok(())
            }
            Scrolled(attempt, ok) => {
                if self.timeline_is_open() {
                    if ok {
                        self.scrolled = true
                    } else if attempt < 4 && !self.scrolled {
                        self.scroll = Some(ctx.set_timeout(
                            std::time::Duration::from_millis(80),
                            Scroll(attempt + 1),
                        ));
                    }
                }
                Ok(())
            }
            Scheme(s) => {
                self.scheme = s;
                Ok(())
            }
            Tick => {
                let previous = self.now.date_naive();
                let time = Utc::now();
                let device = device_zone();
                let adjust = time < self.now.to_utc()
                    || time - self.now.to_utc() > Span::seconds(90)
                    || device != self.reminder_zone;
                if self.options.zone.is_empty() && self.display != device {
                    self.display = device;
                    self.reload()
                }
                self.now = Utc::now().with_timezone(&self.display);
                if previous != self.now.date_naive() && self.date == previous {
                    self.date = self.now.date_naive();
                    self.reload()
                }
                if adjust || self.next_reminder.is_some_and(|at| time >= at) {
                    self.check_reminders();
                }
                if self.options.sync && self.recovery.is_none() {
                    self.schedule(ctx, false);
                }
                self.arm(ctx);
                Ok(())
            }
            Benchmark(step) => {
                self.measure(step, ctx);
                Ok(())
            }
            Smoke(step) => {
                self.run_test(step, ctx);
                Ok(())
            }
            Close | Quit | Hooked(_) | Answer(_) | CloseSetting(_) | Restored(_) => {
                self.closing(message, ctx)
            }
            ResetNotice => {
                self.notice.clear();
                Ok(())
            }
            Page(page) => {
                if self.page == crate::app::Page::Confirm && self.previous == page {
                    self.confirm = None;
                    self.page = page;
                } else {
                    self.navigate(page);
                    if page == crate::app::Page::Search {
                        self.find();
                    }
                }
                Ok(())
            }
            FocusSearch => {
                let _ = self.search.request_focus();
                Ok(())
            }
            ScheduleDay(day) => {
                self.show_date(day);
                if self.size.width < 980. {
                    self.drawer = true;
                } else if self.options.collapsed {
                    self.options.collapsed = false;
                }
                Ok(())
            }
            Select(day, open) => {
                if open {
                    self.mode = crate::app::Mode::Day;
                }
                self.show_date(day);
                Ok(())
            }
            RangePreview(value) => {
                self.selecting = value;
                Ok(())
            }
            DraftRange(range) => {
                self.selecting = None;
                self.draft_range(range)
            }
            Preview(_) | Pick(_) | DropAt(_) | Move | MoveDate(_) | MoveClock(_) | MoveLate(_)
            | Offset(_) | ApplyMove => self.movement(message),
            Mode(m) => {
                self.mode = m;
                self.options.mode = m;
                let day = if self.mode == crate::app::Mode::WorkWeek
                    && self.date.weekday().num_days_from_monday() >= 5
                {
                    demo::monday(self.date) + Span::days(7)
                } else {
                    self.date
                };
                self.show_date(day);
                self.preferences()
            }
            MonthOverview(value) => self.update_options(|o| o.month_overview = value),
            OpenMonth(day) => {
                self.mode = crate::app::Mode::Month;
                self.show_date(day);
                Ok(())
            }
            FirstDay(offset) => {
                self.options.first_day = offset.min(6);
                self.reload();
                self.preferences()
            }
            Days(n) => {
                self.options.multi_days = n.clamp(2, 7);
                self.reload();
                self.preferences()
            }
            Today => {
                self.show_date(today(self.display));
                Ok(())
            }
            Step(delta) => {
                let day = navigation::step(self.date, self.mode, &self.options, delta);
                if let Some(day) = day {
                    self.show_date(day)
                } else {
                    self.error("This date is outside the calendar.")
                }
                Ok(())
            }
            CloseSidebar => {
                self.drawer = false;
                Ok(())
            }
            ToggleSidebar if self.size.width < 980. => {
                self.drawer = !self.drawer;
                Ok(())
            }
            ToggleSidebar => {
                self.options.collapsed = !self.options.collapsed;
                self.preferences()
            }
            ToggleCalendar(id, visible) => {
                if visible {
                    self.options.hidden.remove(&id);
                } else {
                    self.options.hidden.insert(id);
                }
                self.options.active = None;
                self.reload();
                self.preferences()
            }
            Plan(request) => self.planning(request),
            DefaultReminder(lead) => {
                self.options.default_reminder = lead;
                self.preferences()
            }
            Filter(change) => {
                self.filter(change);
                Ok(())
            }
            Search(query) => {
                if self.page == crate::app::Page::Calendar {
                    self.filters = filters::Filters::new(self.date);
                }
                self.query = query;
                self.find();
                Ok(())
            }
            Show(key, action) => self.event_action(key, action),
            Zone(text) => {
                self.zone_input = text;
                Ok(())
            }
            Secondary(text) => {
                self.secondary_input = text;
                Ok(())
            }
            ApplyZone => self.apply_zones(),
            Theme(t) => {
                self.options.theme = t;
                self.preferences()
            }
            Custom(value) => {
                self.options.accent = value;
                self.preferences()
            }
            Dark(d) => {
                self.options.custom_dark = d;
                self.preferences()
            }
            Clock(value) => {
                self.options.twenty_four = value;
                self.preferences()
            }
            Reduced(value) => {
                self.options.reduced = value;
                self.preferences()
            }
            Duration(value) => {
                self.options.duration = value;
                self.preferences()
            }
            Scale(value) => {
                self.options.hour_height = value;
                self.preferences()
            }
            Jump(s) => {
                self.jump = s;
                Ok(())
            }
            Go => {
                if let Ok(date) = self.jump.trim().parse::<Date>() {
                    self.show_date(date);
                    Ok(())
                } else {
                    Err("Enter a date such as 2026-12-16.")
                }
            }
            Automatic(_) | Metered(_) | Client(_) | Configure(_) | Meeting(..) | OpenLink(_)
            | Connect(_) | Reconnect(_) | RefreshAll | Refresh(_) | Cancel | Progress(..)
            | SyncResult(..) | Choose(_) | SwitchSource(..) | SaveSelection | Discover(_) => {
                self.connection(message, ctx)
            }
            Import(request) => self.migration(request, ctx),
            File(kind) => {
                if !ctx.run_window(move |h| {
                    FileSelected(kind, platform::file_dialog(kind, h.as_raw()))
                }) {
                    Err("Couldn’t open the Windows file picker.")
                } else {
                    Ok(())
                }
            }
            FileSelected(kind, Some(path)) => self.file(kind, &path),
            FileSelected(_, None) => Ok(()),
            _ => self.local(message),
        };
        if self.next_reminder != next_before {
            self.arm(ctx);
        }
        if let Err(error) = result {
            self.error(error)
        }
    }
    fn view(&self, _: &Boot, ctx: &mut ViewContext<Self>) -> View {
        if self.checking {
            self.renders.set(self.renders.get() + 1);
        }
        ui::render(self, ctx)
    }
}

impl Daymark {
    pub fn palette(&self) -> Palette {
        self.options
            .theme
            .palette(self.scheme, self.options.accent, self.options.custom_dark)
    }
    pub fn info(&mut self, text: impl Into<String>) {
        self.notice = text.into();
        self.failed = false;
    }
    pub fn error(&mut self, text: impl Into<String>) {
        self.notice = text.into();
        self.failed = true;
    }
    fn timeline_is_open(&self) -> bool {
        self.page == Page::Calendar
            && matches!(
                self.mode,
                Mode::Day | Mode::Week | Mode::Multi | Mode::WorkWeek
            )
    }
    fn persist_bounds(&mut self) -> Check<()> {
        if !self.compact_test
            && let Some(value) = self.placement.take()
        {
            self.profile
                .put("placement.json", &platform::Bounds::from(value))?;
        }
        Ok(())
    }
    // Keep saved and live preferences in sync if the file can't be replaced.
    fn update_options(&mut self, change: impl FnOnce(&mut Options)) -> Check<()> {
        let mut next = self.options.clone();
        change(&mut next);
        self.profile.put("windows.json", &next)?;
        self.options = next;
        Ok(())
    }
    fn preferences(&self) -> Check<()> {
        self.profile.put("windows.json", &self.options)
    }
    fn navigate(&mut self, page: Page) {
        self.drawer = false;
        self.selection.stop();
        self.selecting = None;
        if page != Page::Migration {
            self.transfer.discard();
        }
        if page != Page::Confirm {
            self.confirm = None;
        }
        if page != Page::Edit {
            self.baseline = None;
        }
        if page != Page::Quick {
            self.quick.clear();
        }
        if page != Page::Accounts && !matches!(page, Page::Setup(_)) {
            self.transfer.hint = None;
        }
        if self.page != page {
            self.notice.clear();
            self.failed = false;
            self.drag.stop();
            self.preview = None;
        }
        if self.page == Page::Welcome
            && page != Page::Welcome
            && self.profile.put("started.json", &true).is_err()
        {
            self.error("Couldn’t remember your starting choice.");
        }
        if !matches!(page, Page::Search | Page::Details) && !self.query.is_empty() {
            self.query.clear();
            self.results.clear();
        }
        if page == Page::Diagnostics {
            self.activity.preview = self.diagnostic_snapshot();
        } else {
            self.activity.preview.clear();
        }
        if page == Page::Export {
            self.export = filters::Filters::new(self.date);
        }
        if page == Page::Jump {
            self.jump = self.date.to_string();
        }
        if page == Page::Calendars {
            self.calendar_edit = Calendar {
                id: String::new(),
                name: String::new(),
                color: "Blue".into(),
            };
        }
        if let Page::Setup(Provider::Microsoft) = page {
            self.client.clear();
        }
        self.page = page;
        if page == Page::Edit {
            self.baseline = Some(self.draft.clone());
        }
    }
    fn show_date(&mut self, day: Date) {
        if !(2..=9998).contains(&day.year()) {
            self.error("Choose a year between 2 and 9998.");
            return;
        }
        // Do not silently hide a date that was explicitly requested.
        if self.mode == Mode::WorkWeek && day.weekday().num_days_from_monday() >= 5 {
            self.mode = Mode::Day;
        }
        self.date = day;
        self.navigate(Page::Calendar);
        self.reload();
    }
    pub fn clock(&self, time: NaiveTime) -> String {
        time.format(if self.options.twenty_four {
            "%H:%M"
        } else {
            "%-I:%M %p"
        })
        .to_string()
    }
    pub fn color(&self, id: &str) -> Color {
        self.palette().color(
            self.calendars
                .iter()
                .find(|c| c.id == id)
                .map_or("Blue", |c| &c.color),
        )
    }
    pub fn calendar_name(&self, id: &str) -> &str {
        self.calendars
            .iter()
            .find(|c| c.id == id)
            .map_or("Calendar", |c| c.name.as_str())
    }
    pub fn calendar_label(&self, id: &str) -> String {
        let title = self.calendar_name(id);
        self.owners
            .get(id)
            .and_then(|id| self.account(*id))
            .map_or_else(|| title.to_owned(), |a| format!("{title} · {}", a.label))
    }
    pub fn all_events(&self) -> impl Iterator<Item = &Event> {
        self.library
            .doc
            .events
            .iter()
            .chain(self.accounts.iter().flat_map(|a| a.events.iter()))
    }
    fn reload(&mut self) {
        self.calendars = self.library.doc.calendars.clone();
        self.owners.clear();
        for a in &self.accounts {
            for calendar in a.calendars() {
                self.owners.insert(calendar.id.clone(), a.id);
                self.calendars.push(calendar);
            }
        }
        if let Some(set) = self.options.active.and_then(|i| self.options.sets.get(i)) {
            self.options.hidden = self
                .calendars
                .iter()
                .filter(|c| !set.visible.contains(&c.id))
                .map(|c| c.id.clone())
                .collect();
        }
        if self.filters.calendar.as_ref().is_some_and(|id| {
            self.options.hidden.contains(id) || !self.calendars.iter().any(|c| &c.id == id)
        }) {
            self.filters.calendar = None;
        }
        let (first, days) = self.range();
        let result = model::visible(
            self.all_events(),
            first,
            days,
            self.display,
            &self.options.hidden,
        );
        self.events = result.unwrap_or_else(|error| {
            self.error(error);
            vec![]
        });
        self.projected = self
            .events
            .iter()
            .map(|e| model::project(e, self.display))
            .collect();
        if self.page == Page::Plan {
            self.plan.reset_results();
        }
        if self.page == Page::Search && !self.query.is_empty() {
            self.find()
        }
    }
    fn open_details(&mut self, e: Event) {
        self.current = Some(e);
        self.navigate(Page::Details);
    }
    fn arm(&mut self, ctx: &ComponentContext<Self>) {
        let now = Utc::now();
        let minute =
            60_000 - u64::from(now.second()) * 1_000 - u64::from(now.timestamp_subsec_millis());
        let delay = self
            .next_reminder
            .map_or(minute, |at| (at - now).num_milliseconds().max(10) as u64)
            .min(minute);
        self.timer = Some(ctx.set_timeout(Duration::from_millis(delay + 10), Message::Tick));
    }
}
