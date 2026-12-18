//! Local, opt-in diagnostics. No account data, network, desktop automation or
//! user profiles. Fixture matches Daymark-Native/Benchmarks/Fixture.cs.
use super::*;
use serde_json::json;
use std::time::Instant as Stopwatch;
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        ProcessStatus::*,
        Threading::{GetCurrentProcess, GetCurrentThread, GetProcessTimes, GetThreadTimes},
    },
};

pub fn fixture(anchor: Date) -> Check<Document> {
    let origin = anchor.and_hms_opt(9, 0, 0).unwrap();
    let mut d = Document::default();
    d.calendars.push(Calendar {
        id: "work".into(),
        name: "Work".into(),
        color: "Teal".into(),
    });
    for i in 1_i64..=10_000 {
        let mut start = origin + Span::days(i * 137 % 3653 - 2922) + Span::minutes(15 * (i % 32));
        let all_day = i % 17 == 0;
        if all_day {
            start = start.date().and_time(NaiveTime::MIN);
        }
        let end = if all_day {
            start + Span::days(1 + i % 3)
        } else {
            start + Span::minutes(30 + 15 * (i % 5))
        };
        let title = if i % 101 == 0 {
            format!("Planning review {i}")
        } else {
            format!("Appointment {i}")
        };
        let mut e = Event::new(
            &title,
            start,
            end,
            if i % 4 == 0 { "work" } else { "personal" },
        );
        e.id = Uuid::from_u128((i as u128) << 96);
        e.all_day = all_day;
        e.location = if i % 3 == 0 {
            "Conference room".into()
        } else {
            "Studio".into()
        };
        e.notes = "Quarterly briefing and action items".into();
        use model::Rule;
        e.recurrence = match i % 500 {
            0 => Some(Rule {
                count: Some(520),
                ..Rule::new(1)
            }),
            1 => Some(Rule {
                monthly_pattern: 1,
                ..Rule::new(2)
            }),
            2 => Some(Rule::new(3)),
            3 => Some(Rule {
                count: Some(365),
                interval: 2,
                ..Rule::new(0)
            }),
            _ => None,
        };
        if !all_day && i % 4 == 0 {
            e.anchor(Some(chrono_tz::America::Chicago), false, false)?;
        }
        d.events.push(e);
    }
    d.validate()?;
    Ok(d)
}

#[derive(Clone, Copy)]
pub enum Step {
    Start,
    Turn,
    Committed,
    Settled,
    Hide,
    Hidden,
    Stop,
    Profile(usize, bool),
    Paging(bool),
    Inactive(usize, bool),
    Unhide(usize),
}
pub(super) struct Run {
    start: Stopwatch,
    turn: Stopwatch,
    startup: f64,
    index: usize,
    count: usize,
    pages: Vec<f64>,
    readings: Vec<serde_json::Value>,
    idle_cpu: u64,
    idle_thread: u64,
    idle_renders: u64,
    pub(super) reduced: bool,
    profile_turns: bool,
    visible: Option<serde_json::Value>,
    previous: Date,
}
const IDLE: [(Mode, bool); 7] = [
    (Mode::Month, false),
    (Mode::Week, false),
    (Mode::Week, true),
    (Mode::Day, true),
    (Mode::Agenda, true),
    (Mode::Month, true),
    (Mode::Week, false),
];
const VIEWS: [(Mode, usize); 4] = [
    (Mode::Month, 24),
    (Mode::Week, 12),
    (Mode::Day, 12),
    (Mode::Agenda, 12),
];

fn mib(bytes: usize) -> f64 {
    (bytes as f64 / 1_048_576. * 10.).round() / 10.
}
fn elapsed(timer: Stopwatch) -> f64 {
    (timer.elapsed().as_secs_f64() * 100_000.).round() / 100.
}
fn usage() -> Check<(usize, usize, u64)> {
    let mut mem = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: real sizes and live, writable output buffers are supplied to
    // both Windows APIs. The process pseudo-handle is never closed.
    unsafe {
        let handle = GetCurrentProcess();
        if K32GetProcessMemoryInfo(handle, (&raw mut mem).cast(), mem.cb) == 0
            || GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user) == 0
        {
            return Err("No process metrics.");
        }
    }
    let ticks = |v: FILETIME| u64::from(v.dwLowDateTime) | (u64::from(v.dwHighDateTime) << 32);
    Ok((
        mem.PrivateUsage,
        mem.WorkingSetSize,
        ticks(kernel) + ticks(user),
    ))
}

fn thread_usage() -> Check<u64> {
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the current thread handle is a borrowed pseudo-handle. The
    // four FILETIME outputs are live for the entire synchronous operation.
    if unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err("No thread metrics.");
    }
    let ticks = |v: FILETIME| u64::from(v.dwLowDateTime) | (u64::from(v.dwHighDateTime) << 32);
    Ok(ticks(kernel) + ticks(user))
}
impl Run {
    pub(super) fn new(start: Stopwatch, date: Date) -> Self {
        Self {
            start,
            profile_turns: std::env::args().any(|a| a == "--profile-turns"),
            turn: start,
            startup: 0.,
            index: 0,
            count: 0,
            pages: vec![],
            readings: vec![],
            visible: None,
            idle_cpu: 0,
            idle_thread: 0,
            idle_renders: 0,
            reduced: std::env::args().any(|a| a == "--reduced"),
            previous: date,
        }
    }
    fn record(&mut self, app: &Daymark) -> Check<()> {
        let (private, working, _) = usage()?;
        self.pages.sort_by(f64::total_cmp);
        let n = self.pages.len();
        self.readings.push(json!({
            "mode":app.mode, "measured_pages":n, "last_page_events":app.events.len(),
            "median_ms":self.pages[n/2], "p95_ms":self.pages[(n*95).div_ceil(100)-1],
            "private_mib":mib(private),"working_set_mib":mib(working)
        }));
        self.pages.clear();
        self.count = 0;
        self.index += 1;
        Ok(())
    }
    fn begin_idle(&mut self, app: &Daymark) -> Check<()> {
        self.idle_cpu = usage()?.2;
        self.idle_thread = thread_usage()?;
        self.idle_renders = app.renders.get();
        crate::tray::begin_sample();
        self.turn = Stopwatch::now();
        Ok(())
    }
    fn idle(&self, app: &Daymark) -> Check<serde_json::Value> {
        let ms = elapsed(self.turn);
        let (private, working, cpu) = usage()?;
        let cpu_ms = (cpu - self.idle_cpu) as f64 / 10_000.;
        let ui_ms = (thread_usage()? - self.idle_thread) as f64 / 10_000.;
        Ok(
            json!({"window":crate::tray::end_sample(),"duration_ms":ms,"ui_cpu_ms":ui_ms,"view_builds":app.renders.get()-self.idle_renders,"cpu_ms":cpu_ms,"one_core_percent":(cpu_ms*10_000./ms).round()/100.,
            "private_mib":mib(private),"working_set_mib":mib(working)}),
        )
    }
    fn step(
        &mut self,
        app: &mut Daymark,
        ctx: &ComponentContext<Daymark>,
        step: Step,
    ) -> Check<Option<(u64, Step)>> {
        match step {
            Step::Start => {
                if app.library.doc.events.len() != 10_000
                    || app.events.is_empty()
                    || app.mode != Mode::Month
                {
                    return Err("Unexpected benchmark fixture.");
                }
                self.startup = elapsed(self.start);
                if std::env::args().any(|a| a == "--profile-window") {
                    return Ok(Some((3000, Step::Inactive(0, false))));
                }
                if std::env::args().any(|a| a == "--profile-idle") {
                    return Ok(Some((3200, Step::Profile(0, false))));
                }
                Ok(Some((480, Step::Turn)))
            }
            Step::Unhide(i) => {
                if !crate::tray::show_inactive() {
                    return Err("Could not show the sample calendar.");
                }
                Ok(Some((2300, Step::Inactive(i, false))))
            }
            Step::Inactive(i, measure) => {
                if !measure {
                    self.begin_idle(app)?;
                    return Ok(Some((9_000, Step::Inactive(i, true))));
                }
                let reading = self.idle(app)?;
                println!(
                    "{}",
                    json!({"mode":app.mode,"stage":i,"month_overview":app.options.month_overview,"reading":reading})
                );
                match i {
                    0 => {
                        app.update(Message::Mode(Mode::Week), ctx);
                        Ok(Some((2200, Step::Inactive(1, false))))
                    }
                    1 => {
                        if !crate::tray::hide() {
                            return Err("Tray icon unavailable.");
                        }
                        Ok(Some((1400, Step::Unhide(2))))
                    }
                    2 => {
                        app.update(Message::Mode(Mode::Month), ctx);
                        Ok(Some((2200, Step::Inactive(3, false))))
                    }
                    _ => {
                        std::fs::write(app.profile.root.join("completed"), b"OK")
                            .map_err(|_| "Could not finish.")?;
                        app.quit_after_check(ctx);
                        Ok(None)
                    }
                }
            }
            Step::Profile(i, measure) => {
                if !measure {
                    self.begin_idle(app)?;
                    return Ok(Some((16_000, Step::Profile(i, true))));
                }
                let reading = self.idle(app)?;
                println!(
                    "{}",
                    json!({"mode":app.mode,"reduced":app.options.reduced,"reading":reading})
                );
                if let Some((mode, reduced)) = IDLE.get(i + 1) {
                    app.options.reduced = *reduced;
                    app.update(Message::Mode(*mode), ctx);
                    Ok(Some((3000, Step::Profile(i + 1, false))))
                } else {
                    std::fs::write(app.profile.root.join("completed"), b"OK")
                        .map_err(|_| "Could not complete profiling.")?;
                    app.quit_after_check(ctx);
                    Ok(None)
                }
            }
            Step::Paging(measure) => {
                if !measure {
                    self.begin_idle(app)?;
                    return Ok(Some((9200, Step::Paging(true))));
                }
                let idle = self.idle(app)?;
                println!(
                    "{}",
                    json!({"mode":app.mode,"reading":idle,"reduced":app.options.reduced,"stage":self.index})
                );
                if self.index < VIEWS.len() {
                    app.update(Message::Mode(VIEWS[self.index].0), ctx);
                    Ok(Some((550, Step::Turn)))
                } else if self.index == VIEWS.len() {
                    self.index += 1;
                    app.update(Message::Mode(Mode::Week), ctx);
                    Ok(Some((2400, Step::Paging(false))))
                } else {
                    std::fs::write(app.profile.root.join("completed"), b"OK")
                        .map_err(|_| "Could not complete profiling.")?;
                    app.quit_after_check(ctx);
                    Ok(None)
                }
            }
            Step::Turn => {
                let mode = VIEWS[self.index].0;
                if mode != app.mode || app.page != Page::Calendar || app.failed {
                    return Err("Calendar was changed during the benchmark.");
                }
                self.previous = app.date;
                self.turn = Stopwatch::now();
                app.update(
                    Message::Step(if self.count.is_multiple_of(2) { 1 } else { -1 }),
                    ctx,
                );
                if !ctx.run_window(|_| Message::Benchmark(Step::Committed)) {
                    return Err("Window unavailable.");
                }
                Ok(None)
            }
            Step::Committed => {
                let ms = elapsed(self.turn);
                if app.date == self.previous || app.failed || app.events.is_empty() {
                    return Err("A benchmark page did not change.");
                }
                if self.count >= 3 {
                    self.pages.push(ms);
                }
                self.count += 1;
                if self.count < VIEWS[self.index].1 {
                    return Ok(Some((40, Step::Turn)));
                }
                self.record(app)?;
                if self.profile_turns {
                    return Ok(Some((2400, Step::Paging(false))));
                }
                if self.index < VIEWS.len() {
                    app.update(Message::Mode(VIEWS[self.index].0), ctx);
                    Ok(Some((550, Step::Turn)))
                } else {
                    app.update(Message::Mode(Mode::Week), ctx);
                    Ok(Some((3000, Step::Settled)))
                }
            }
            Step::Settled => {
                if !app.scrolled {
                    return Err("Benchmark timeline was unavailable.");
                }
                self.begin_idle(app)?;
                Ok(Some((65_000, Step::Hide)))
            }
            Step::Hide => {
                self.visible = Some(self.idle(app)?);
                if !crate::tray::hide() {
                    return Err("Tray icon unavailable.");
                }
                Ok(Some((1500, Step::Hidden)))
            }
            Step::Hidden => {
                self.begin_idle(app)?;
                Ok(Some((65_000, Step::Stop)))
            }
            Step::Stop => {
                if !crate::tray::hidden() {
                    return Err("Window was restored during the tray measurement.");
                }
                let hidden = self.idle(app)?;
                println!(
                    "{}",
                    json!({
                        "version":env!("CARGO_PKG_VERSION"),"events":app.library.doc.events.len(),
                        "month_overview":app.options.month_overview,"reduced_motion":self.reduced,"first_window_callback_ms":self.startup,"views":self.readings,
                        "visible":self.visible, "tray":hidden
                    })
                );
                std::fs::write(app.profile.root.join("completed"), b"OK")
                    .map_err(|_| "Invalid benchmark result.")?;
                app.quit_after_check(ctx);
                Ok(None)
            }
        }
    }
}

impl Daymark {
    pub(super) fn quit_after_check(&self, ctx: &ComponentContext<Self>) {
        crate::tray::allow_exit(true);
        let _ = ctx.close_window();
    }
    pub(super) fn measure(&mut self, step: Step, ctx: &ComponentContext<Self>) {
        if let Some(mut run) = self.benchmark.take() {
            match run.step(self, ctx, step) {
                Ok(Some((ms, next))) => {
                    self.smoke =
                        Some(ctx.set_timeout(Duration::from_millis(ms), Message::Benchmark(next)))
                }
                Err(error) => {
                    eprintln!("{error}");
                    self.quit_after_check(ctx);
                }
                _ => {}
            }
            self.benchmark = Some(run);
        }
    }
}
