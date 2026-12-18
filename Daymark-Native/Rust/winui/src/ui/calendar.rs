use super::*;
use crate::app::{EventAction, EventKey, Handle};

fn span_text(e: &Event, app: &Daymark) -> String {
    if e.all_day {
        "All day".into()
    } else if e.is_marker() {
        app.clock(e.start.time())
    } else {
        format!(
            "{} – {}",
            app.clock(e.start.time()),
            app.clock(e.end.time())
        )
    }
}
fn date_title(first: Date, days: u32) -> String {
    let last = first + Span::days((days - 1) as i64);
    if first == last {
        first.format("%-d %B %Y").to_string()
    } else if first.year() != last.year() {
        format!(
            "{} – {}",
            first.format("%b %-d, %Y"),
            last.format("%b %-d, %Y")
        )
    } else if first.month() != last.month() {
        format!("{} – {}", first.format("%b %-d"), last.format("%b %-d, %Y"))
    } else {
        format!("{} – {}", first.format("%b %-d"), last.format("%-d, %Y"))
    }
}
fn indices(app: &Daymark, date: Date) -> Vec<usize> {
    let start = date.and_time(NaiveTime::MIN);
    let end = start + Span::days(1);
    let mut ids: Vec<_> = app
        .projected
        .iter()
        .enumerate()
        .filter(|(_, e)| Event::on_days(e.start, e.end, start, end))
        .map(|(i, _)| i)
        .collect();
    ids.sort_by_key(|i| (!app.projected[*i].all_day, app.projected[*i].start));
    ids
}

struct EventMenu {
    remote: bool,
    series: bool,
    callback: Callback<Key>,
}
impl EventMenu {
    fn new(ctx: Ctx<'_>, e: &Event, search: bool) -> Self {
        let key = EventKey::new(e, search);
        Self {
            remote: e.calendar_id.starts_with("remote-"),
            series: e.series_id.is_some(),
            callback: ctx.callback(move |item: Key| {
                let action = match item.as_str() {
                    Some("edit") => EventAction::Edit,
                    Some("series") => EventAction::Series,
                    Some("move") => EventAction::Move,
                    Some("copy") => EventAction::Duplicate,
                    Some("delete") => EventAction::Remove,
                    _ => EventAction::Open,
                };
                Msg::Show(key, action)
            }),
        }
    }
    fn view(&self) -> Menu {
        let mut items = vec![MenuItem::item("open", "View details")];
        if !self.remote {
            items.push(MenuItem::separator("edit-group"));
            items.push(MenuItem::item(
                "edit",
                if self.series {
                    "Edit this occurrence…"
                } else {
                    "Edit…"
                },
            ));
            if self.series {
                items.push(MenuItem::item("series", "Edit series…"));
            }
            items.push(MenuItem::item("move", "Move…"));
            items.push(MenuItem::item("copy", "Duplicate…"));
            items.push(MenuItem::separator("remove-group"));
            items.push(MenuItem::item(
                "delete",
                if self.series {
                    "Skip occurrence…"
                } else {
                    "Delete…"
                },
            ));
        }
        Menu::new(items, self.callback.clone())
    }
}
fn details(e: &Event, search: bool) -> Msg {
    Msg::Show(EventKey::new(e, search), EventAction::Open)
}

struct AppointmentRow {
    clock: String,
    title: String,
    location: String,
    color: Color,
    click: Callback<()>,
    menu: EventMenu,
}
impl AppointmentRow {
    fn new(app: &Daymark, ctx: Ctx<'_>, e: &Event, search: bool, date: bool) -> Self {
        let clock = if date {
            format!(
                "{}  ·  {}",
                e.start.format("%a, %b %-d, %Y"),
                span_text(e, app)
            )
        } else if e.all_day {
            "All day".into()
        } else if e.start.date() < app.date {
            format!("Until {}", app.clock(e.end.time()))
        } else {
            app.clock(e.start.time())
        };
        Self {
            clock,
            title: e.title.clone(),
            location: e.location.clone(),
            color: app.color(&e.calendar_id),
            click: ctx.message(details(e, search)),
            menu: EventMenu::new(ctx, e, search),
        }
    }
    fn view(&self, p: Palette) -> View {
        let mut details = vec![
            strong(&self.clock, 13.5, p.ink).into(),
            label(&self.title, 15., p.ink)
                .max_lines(2)
                .text_wrapping(TextWrapping::Wrap)
                .into(),
        ];
        if !self.location.is_empty() {
            details.push(label(&self.location, 12., p.subtle).into());
        }
        let marker = Grid::new().width(14.).children((
            Border::new()
                .background(p.line)
                .width(1.)
                .margin(Thickness::new(0., 10., 0., 0.)),
            dot(self.color)
                .vertical_alignment(V::Top)
                .margin(Thickness::new(0., 5., 0., 0.)),
        ));
        let row = Button::new()
            .style(ButtonStyle::Subtle)
            .padding(pad(3., 6.))
            .horizontal_alignment(H::Stretch)
            .horizontal_content_alignment(H::Stretch)
            .automation_name(format!("{}  {}", self.clock, self.title))
            .content(
                Grid::new()
                    .columns([L::Auto, L::STAR])
                    .column_spacing(12.)
                    .children((marker, column(2., details).grid_column(1))),
            )
            .on_click(self.click.clone());
        Border::new().content(row).menu(self.menu.view())
    }
}
pub fn sidebar(app: &Daymark, ctx: Ctx<'_>, p: Palette, width: f64) -> View {
    let day = app.date;
    let month = day.format("%-d %B").to_string();
    let when = column(
        0.,
        (
            label(
                day.format("%A").to_string(),
                (width * 0.149).min(45.),
                p.ink,
            )
            .font_family("Georgia"),
            label(month, (width * 0.11).min(31.), p.ink).font_family("Georgia"),
        ),
    )
    .margin(Thickness::new(4., 16., 0., 16.));
    let appointments: Vec<_> = indices(app, day)
        .into_iter()
        .map(|i| AppointmentRow::new(app, ctx, &app.projected[i], false, false))
        .collect();
    let due: Vec<_> = app
        .due_on(day)
        .map(|t| {
            let id = t.id;
            (
                t.title.clone(),
                ctx.callback(move |v: Option<bool>| Msg::TaskDone(id, v.unwrap_or_default())),
            )
        })
        .collect();
    let available = appointments.is_empty();
    let schedule: View = if available {
        column(
            4.,
            (
                label("Nothing scheduled", 15., p.subtle).margin(pad(6., 10.)),
                subtle(ctx, "+   Add an event", Msg::New(day, 540)),
            ),
        )
        .into()
    } else if appointments.len() < 14 {
        column(
            4.,
            appointments
                .iter()
                .map(|item| item.view(p))
                .collect::<Vec<_>>(),
        )
        .into()
    } else {
        repeated(appointments, move |item| item.view(p)).into()
    };
    let agenda = if due.is_empty() {
        schedule
    } else {
        let mut children = vec![];
        if !available {
            children.push(schedule);
        }
        children.push(
            strong(
                if day == app.now.date_naive() {
                    "Due today"
                } else {
                    "Due this day"
                },
                14.,
                p.subtle,
            )
            .margin(pad(0., 5.))
            .into(),
        );
        let editable = !app.editing() && app.page != Page::Confirm;
        children.push(
            repeated(due, move |(title, on)| {
                CheckBox::new()
                    .automation_name(title)
                    .is_enabled(editable)
                    .content(title.as_str())
                    .is_checked(false)
                    .on_is_checked_changed(on.clone())
                    .into()
            })
            .into(),
        );
        column(3., children).into()
    };
    let title = Grid::new().columns([L::STAR, L::Auto]).children((
        strong("Calendars", 18., p.ink).vertical_alignment(V::Center),
        symbol(
            ctx,
            "Manage calendars",
            "\u{e712}",
            Msg::Page(Page::Calendars),
            p,
        )
        .grid_column(1),
    ));
    let mut calendars = vec![];
    if !app.options.sets.is_empty() {
        let selected = app.options.active.map(|i| i + 1).or_else(|| {
            (app.options.show_tasks
                && app.options.task_list.is_none()
                && app
                    .calendars
                    .iter()
                    .all(|c| !app.options.hidden.contains(&c.id)))
            .then_some(0)
        });
        calendars.push(
            ComboBox::new()
                .horizontal_alignment(H::Stretch)
                .automation_name("Calendar set")
                .placeholder_text("Custom selection")
                .items_source(
                    std::iter::once("All calendars".to_owned())
                        .chain(app.options.sets.iter().map(|s| s.name.clone())),
                )
                .selected_index(selected)
                .on_selection_changed(ctx.callback(|i: Option<usize>| match i {
                    Some(index) => Msg::ActivateSet(index.checked_sub(1)),
                    None => Msg::ResetNotice,
                }))
                .into(),
        );
    }
    for cal in &app.calendars {
        let id = cal.id.clone();
        let provider = app
            .owners
            .get(&id)
            .and_then(|a| app.account(*a))
            .map(|a| a.provider.name());
        let visible = !app.options.hidden.contains(&id);
        let color = p.color(&cal.color);
        let name = match provider {
            Some(name) => format!("{} · {name}", cal.name),
            None => cal.name.clone(),
        };
        let marker = Border::new()
            .width(16.)
            .height(16.)
            .corner_radius(4.)
            .background(if visible { color } else { Color::transparent() })
            .border_thickness(1.)
            .border_brush(color)
            .content(glyph(
                if visible { "\u{e73e}" } else { "" },
                10.,
                readable(paper_text(color), color),
            ));
        let button = Button::new()
            .style(ButtonStyle::Subtle)
            .automation_name(format!("{} {name}", if visible { "Hide" } else { "Show" }))
            .padding(pad(4., 4.))
            .horizontal_alignment(H::Stretch)
            .horizontal_content_alignment(H::Stretch)
            .content(
                Grid::new()
                    .columns([L::Auto, L::STAR])
                    .column_spacing(10.)
                    .children((
                        marker,
                        label(name, 14., if visible { p.ink } else { p.subtle })
                            .vertical_alignment(V::Center)
                            .grid_column(1),
                    )),
            )
            .on_click(ctx.message(Msg::ToggleCalendar(id, !visible)));
        calendars.push(button.tooltip(app.calendar_label(&cal.id)));
    }
    let status = if app.profile.demo {
        "Sample calendar".to_owned()
    } else if app.job.is_some() {
        "Syncing calendars…".into()
    } else if app.paused.is_some() {
        "Sync paused".into()
    } else if !app.issues.is_empty() || !app.broken.is_empty() {
        "Check accounts".into()
    } else if let Some(latest) = app
        .accounts
        .iter()
        .filter(|a| !a.selected.is_empty())
        .map(|a| a.refreshed)
        .min()
    {
        let mins = (Utc::now() - latest).num_minutes();
        if mins < 1 {
            "Synced just now".into()
        } else if mins < 60 {
            format!("Synced {mins} min ago")
        } else {
            format!(
                "Synced {}",
                latest.with_timezone(&app.display).format("%b %-d, %H:%M")
            )
        }
    } else {
        "Connect calendars".into()
    };
    let bottom = Grid::new().columns([L::STAR, L::Auto]).children((
        Button::new()
            .style(ButtonStyle::Subtle)
            .padding(pad(4., 6.))
            .automation_name("Calendar accounts and sync")
            .horizontal_alignment(H::Left)
            .content(row(
                9.,
                (
                    glyph("\u{e895}", 15., p.subtle),
                    label(status, 13., p.subtle),
                ),
            ))
            .on_click(ctx.message(Msg::Page(Page::Accounts))),
        symbol(ctx, "Settings", "\u{e713}", Msg::Page(Page::Settings), p).grid_column(1),
    ));
    let max_h = (app.size.height * 0.24).clamp(114., 265.);
    Border::new()
        .background(p.margin)
        .border_thickness(Thickness::new(0., 0., 1., 0.))
        .border_brush(p.line)
        .padding(pad(19., 12.))
        .content(
            Grid::new()
                .rows([L::Auto, L::STAR, L::Auto, L::Auto, L::Auto])
                .children((
                    when,
                    ScrollViewer::new().grid_row(1).content(agenda),
                    title.grid_row(2).margin(Thickness::new(4., 12., 0., 6.)),
                    ScrollViewer::new()
                        .max_height(max_h)
                        .grid_row(3)
                        .content(column(2., calendars)),
                    bottom.grid_row(4).margin(Thickness::new(0., 20., 0., 0.)),
                )),
        )
        .into()
}
fn paper_text(c: Color) -> Color {
    if u32::from(c.r) + u32::from(c.g) * 2 + u32::from(c.b) > 570 {
        rgb(0)
    } else {
        rgb(0xffffff)
    }
}

fn toolbar(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let (first, days) = app.range();
    let wide = main_width(app) >= 943.;
    let compact = app.size.width < 980. || app.options.collapsed;
    let title = match app.mode {
        Mode::Year => app.date.year().to_string(),
        Mode::Month => app.date.format("%B %Y").to_string(),
        _ => date_title(first, days),
    };
    let mut left: Vec<View> = vec![
        action(
            ctx,
            if wide { "+   New event" } else { "+   New" },
            Msg::New(app.date, 540),
            p,
        )
        .into(),
        plain(ctx, "Today", Msg::Today).into(),
        symbol(ctx, "Previous", "\u{e76b}", Msg::Step(-1), p).into(),
        symbol(ctx, "Next", "\u{e76c}", Msg::Step(1), p).into(),
        Button::new()
            .style(ButtonStyle::Subtle)
            .automation_name(format!("Go to date  {title}"))
            .content(row(
                9.,
                (
                    strong(&title, if wide { 17. } else { 14. }, p.ink),
                    glyph("\u{e70d}", 11., p.ink),
                ),
            ))
            .on_click(ctx.message(Msg::Page(Page::Jump)))
            .into(),
    ];
    if app.mode == Mode::Month {
        let (label, icon) = if app.options.month_overview {
            ("Show appointment titles", "\u{e8fd}")
        } else {
            ("Show month overview", "\u{e80a}")
        };
        left.push(
            symbol(
                ctx,
                label,
                icon,
                Msg::MonthOverview(!app.options.month_overview),
                p,
            )
            .tooltip(label),
        );
    } else if main_width(app) > 1040. && title.len() < 22 {
        let name = app
            .display
            .name()
            .rsplit('/')
            .next()
            .unwrap_or("UTC")
            .replace('_', " ");
        left.push(
            subtle(ctx, &name, Msg::Page(Page::Settings))
                .max_width(140.)
                .into(),
        );
    }
    let mut right = vec![];
    for (view, title) in [
        (Mode::Day, "Day"),
        (Mode::Week, "Week"),
        (Mode::Month, "Month"),
        (Mode::Agenda, "Agenda"),
    ] {
        let selected = app.mode == view;
        right.push(
            Border::new()
                .background(if selected {
                    p.tint
                } else {
                    Color::transparent()
                })
                .corner_radius(5.)
                .content(
                    Button::new()
                        .style(ButtonStyle::Subtle)
                        .padding(pad(if wide { 14. } else { 8. }, 6.))
                        .automation_name(if selected {
                            format!("{title} view, selected")
                        } else {
                            format!("{title} view")
                        })
                        .content(strong(
                            title,
                            14.,
                            if selected {
                                readable(p.main, p.tint)
                            } else {
                                p.ink
                            },
                        ))
                        .on_click(ctx.message(Msg::Mode(view))),
                )
                .into(),
        );
    }
    let selected = match app.mode {
        Mode::WorkWeek => "Work",
        Mode::Year => "Year",
        Mode::Multi => "Days",
        _ => "More views",
    };
    let extra = matches!(app.mode, Mode::WorkWeek | Mode::Year | Mode::Multi);
    let menu = Menu::new(
        [
            MenuItem::item("work", "Work Week"),
            MenuItem::item("days", format!("{} days", app.options.multi_days)),
            MenuItem::item("year", "Year"),
            MenuItem::separator("actions"),
            MenuItem::item("find", "Find time…"),
            MenuItem::item("quick", "Quick Add…"),
            MenuItem::item("calendars", "Manage calendars…"),
        ],
        ctx.callback(|k: Key| match k.as_str() {
            Some("work") => Msg::Mode(Mode::WorkWeek),
            Some("days") => Msg::Mode(Mode::Multi),
            Some("year") => Msg::Mode(Mode::Year),
            Some("find") => Msg::Plan(Plan::Find(None)),
            Some("quick") => Msg::Page(Page::Quick),
            _ => Msg::Page(Page::Calendars),
        }),
    );
    let more = Button::new()
        .style(ButtonStyle::Subtle)
        .padding(pad(7., 6.))
        .automation_name(selected);
    let more = if extra {
        more.content(row(
            6.,
            (
                strong(selected, 14., readable(p.main, p.tint)),
                glyph("\u{e70d}", 10., p.ink),
            ),
        ))
    } else {
        more.content(glyph("\u{e712}", 15., p.ink))
    };
    right.push(
        Border::new()
            .background(if extra { p.tint } else { Color::transparent() })
            .corner_radius(5.)
            .content(more.menu(menu))
            .tooltip("More views and actions"),
    );
    if wide {
        right.push(
            symbol(ctx, "Find time", "\u{e823}", Msg::Plan(Plan::Find(None)), p)
                .tooltip("Find time (Ctrl+P)"),
        );
    }
    right.push(symbol(ctx, "Tasks", "\u{e73a}", Msg::Page(Page::Tasks), p).tooltip("Tasks"));
    if compact {
        right.push(
            symbol(
                ctx,
                "Connect calendars",
                "\u{e77b}",
                Msg::Page(Page::Accounts),
                p,
            )
            .tooltip("Accounts"),
        );
    }
    right.push(
        symbol(ctx, "Settings", "\u{e713}", Msg::Page(Page::Settings), p).tooltip("Settings"),
    );
    let primary = row(if wide { 6. } else { 2. }, left);
    let secondary = row(0., right).horizontal_alignment(H::Right);
    if main_width(app)
        < if wide || extra || title.len() > 22 {
            980.
        } else {
            846.
        }
    {
        column(3., (primary, secondary)).margin(pad(14., 5.)).into()
    } else {
        Grid::new()
            .columns([L::STAR, L::Auto])
            .margin(pad(16., 11.))
            .children((primary, secondary.grid_column(1)))
            .into()
    }
}

pub fn page(app: &Daymark, ctx: &mut ViewContext<Daymark>, p: Palette) -> View {
    let area = match app.mode {
        Mode::Month => month(app, ctx, p),
        Mode::Agenda => agenda(app, ctx, p),
        Mode::Year => year(app, ctx, p),
        Mode::Week | Mode::WorkWeek | Mode::Multi | Mode::Day => timeline(app, ctx, p),
    };
    Grid::new()
        .rows([L::Auto, L::STAR])
        .children((
            toolbar(app, ctx, p),
            Border::new().grid_row(1).content(area),
        ))
        .into()
}
pub fn results(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let mut views = super::filters::search(app, ctx, p);
    if app.results.is_empty() {
        views.push(heading("No matching appointments", p).into())
    } else {
        let found = app
            .results
            .iter()
            .map(|e| AppointmentRow::new(app, ctx, &model::project(e, app.display), true, true))
            .collect();
        views.push(repeated(found, move |item| item.view(p)).into());
    }
    panel(ctx, p, "Search results", Page::Calendar, views)
}

enum AgendaRow {
    Date(String),
    Task(String, Callback<Option<bool>>),
    Event(AppointmentRow),
}
fn agenda(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let mut items = vec![];
    for i in 0..14 {
        let day = app.date + Span::days(i);
        let ids = indices(app, day);
        let tasks: Vec<_> = app.due_on(day).collect();
        if ids.is_empty() && tasks.is_empty() {
            continue;
        }
        items.push(AgendaRow::Date(day.format("%A, %B %-d").to_string()));
        for task in tasks {
            let id = task.id;
            items.push(AgendaRow::Task(
                task.title.clone(),
                ctx.callback(move |v: Option<bool>| Msg::TaskDone(id, v.unwrap_or(false))),
            ));
        }
        for i in ids {
            items.push(AgendaRow::Event(AppointmentRow::new(
                app,
                ctx,
                &app.projected[i],
                false,
                true,
            )));
        }
    }
    if items.is_empty() {
        return column(
            6.,
            (
                heading("Two clear weeks", p),
                body("No visible appointments or tasks are due in this range.", p),
            ),
        )
        .margin(pad(26., 10.))
        .into();
    }
    let list = repeated(items, move |item| match item {
        AgendaRow::Date(date) => column(3., (rule(p), heading(date, p)))
            .margin(pad(0., 6.))
            .into(),
        AgendaRow::Task(title, changed) => CheckBox::new()
            .automation_name(title)
            .content(title.as_str())
            .is_checked(false)
            .on_is_checked_changed(changed.clone())
            .into(),
        AgendaRow::Event(appointment) => appointment.view(p),
    });
    ScrollViewer::new()
        .content(list.margin(pad(26., 10.)))
        .into()
}
fn overview_day(
    app: &Daymark,
    ctx: Ctx<'_>,
    p: Palette,
    day: Date,
    info: &model::MonthDay,
) -> View {
    let selected = day == app.date;
    let today = day == app.now.date_naive();
    let muted = day.month() != app.date.month();
    let count = info.count;
    let label_count = match count {
        0 => "No appointments".to_owned(),
        1 => "1 appointment".to_owned(),
        _ => format!("{count} appointments"),
    };
    let name = format!(
        "{}{}{} · {label_count}",
        day.format("%A, %B %-d, %Y"),
        if today { ", today" } else { "" },
        if selected { ", selected" } else { "" }
    );
    let small = app.size.height < 635. || main_width(app) < 805.;
    let mut bars = Vec::<View>::new();
    for &id in &info.calendars {
        let color = app.color(&app.projected[id].calendar_id);
        bars.push(
            Border::new()
                .background(color)
                .corner_radius(2.)
                .height(4.)
                .width(if small { 11. } else { 16. })
                .into(),
        );
    }
    let ink = if today {
        p.on_main
    } else if muted {
        p.subtle
    } else {
        p.ink
    };
    let number = Border::new()
        .min_width(27.)
        .height(26.)
        .corner_radius(7.)
        .padding(pad(3., 0.))
        .background(if today { p.main } else { Color::transparent() })
        .content(
            strong(day.day().to_string(), if small { 14. } else { 16. }, ink)
                .text_alignment(TextAlignment::Center)
                .vertical_alignment(V::Center),
        );
    let mut line: Vec<View> = vec![number.into()];
    if count > 0 {
        let summary = if count > 999 {
            "999+".into()
        } else {
            count.to_string()
        };
        line.push(
            label(summary, 12., p.subtle)
                .grid_column(1)
                .horizontal_alignment(H::Right)
                .vertical_alignment(V::Center)
                .margin(pad(4., 0.))
                .into(),
        );
    }
    let header = Grid::new().columns([L::Auto, L::STAR]).children(line);
    let mut parts: Vec<View> = vec![header.into()];
    if count > 0 {
        parts.push(
            row(3., bars)
                .horizontal_alignment(H::Left)
                .margin(pad(4., 0.))
                .into(),
        );
    }
    let surface = column(if small { 2. } else { 8. }, parts);
    let button = Button::new()
        .style(ButtonStyle::Subtle)
        .automation_name(&name)
        .automation_help_text("Open this date’s schedule")
        .horizontal_alignment(H::Stretch)
        .vertical_alignment(V::Stretch)
        .horizontal_content_alignment(H::Stretch)
        .vertical_content_alignment(V::Center)
        .min_width(0.)
        .min_height(0.)
        .padding(if small { pad(3., 1.) } else { pad(8., 3.) })
        .content(surface)
        .on_click(ctx.message(Msg::ScheduleDay(day)));
    let fill = if selected {
        p.tint
    } else if muted {
        blend(p.paper, p.margin, 0.45)
    } else {
        p.paper
    };
    Border::new()
        .background(fill)
        .border_brush(if selected { p.main } else { p.line })
        .border_thickness(if selected { 1.5 } else { 1. })
        .corner_radius(7.)
        .margin(pad(2., 2.))
        .content(button)
        .tooltip(name)
}

fn month(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let (first, _) = app.range();
    let mut cells: Vec<View> = vec![];
    let h = ((app.size.height - 188.) / 6.).max(50.);
    let capacity = (((h - 32.) / 22.).floor() as usize).clamp(1, model::MONTH_TITLES);
    for i in 0..7 {
        let name = (first + Span::days(i)).format("%a").to_string();
        cells.push(
            strong(name, 13., p.subtle)
                .text_alignment(TextAlignment::Center)
                .grid_column(i as i32)
                .padding(7.)
                .into(),
        );
    }
    for (i, info) in model::month_days(&app.projected, first).iter().enumerate() {
        let day = first + Span::days(i as i64);
        if app.options.month_overview {
            cells.push(
                Border::new()
                    .grid_column(i as i32 % 7)
                    .grid_row(1 + i as i32 / 7)
                    .content(overview_day(app, ctx, p, day, info))
                    .into(),
            );
            continue;
        }
        let selected = day == app.date;
        let count = info.count;
        let shown = if count > capacity {
            capacity - 1
        } else {
            count
        };
        let mut items = vec![];
        let highlight = day == app.now.date_naive();
        let color = if highlight {
            p.main
        } else if day.month() != app.date.month() {
            p.subtle
        } else {
            p.ink
        };
        items.push(
            Button::new()
                .style(ButtonStyle::Subtle)
                .height(26.)
                .min_height(0.)
                .padding(0.)
                .automation_name(day.format("%A, %B %-d").to_string())
                .horizontal_alignment(H::Stretch)
                .content(strong(day.day().to_string(), 14., color))
                .on_click(ctx.message(Msg::Select(day, selected)))
                .into(),
        );
        for &id in info.titles.iter().take(shown) {
            let e = &app.projected[id];
            let c = app.color(&e.calendar_id);
            let fill = blend(p.paper, c, if p.dark { 0.29 } else { 0.24 });
            let text = if e.all_day {
                e.title.clone()
            } else {
                format!("{}  {}", app.clock(e.start.time()), e.title)
            };
            // SubtleButtonStyle animates brush changes. Keep frequently replaced
            // calendar colors on a non-animated layer below the button.
            let content = Button::new()
                .style(ButtonStyle::Subtle)
                .automation_name(&text)
                .horizontal_alignment(H::Stretch)
                .horizontal_content_alignment(H::Left)
                .height(21.)
                .min_height(0.)
                .padding(pad(4., 0.))
                .content(label(text, 11.5, readable(p.ink, fill)))
                .on_click(ctx.message(details(e, false)));
            items.push(
                Border::new()
                    .background(fill)
                    .corner_radius(4.)
                    .content(content)
                    .menu(EventMenu::new(ctx, e, false).view()),
            );
        }
        if count > shown {
            items.push(
                subtle(
                    ctx,
                    &format!("+{} more", count - shown),
                    Msg::ScheduleDay(day),
                )
                .min_height(0.)
                .height(21.)
                .padding(0.)
                .into(),
            );
        }
        let border = Border::new()
            .background(if selected { p.tint } else { p.paper })
            .border_brush(p.line)
            .border_thickness(Thickness::new(1., 1., 0., 0.))
            .padding(pad(3., 1.))
            .grid_column(i as i32 % 7)
            .grid_row(1 + i as i32 / 7)
            .on_double_tapped(ctx.message(Msg::New(day, 540)))
            .content(column(1., items));
        cells.push(border.into());
    }
    Grid::new()
        .rows(std::iter::once(L::Auto).chain([L::STAR; 6]))
        .columns([L::STAR; 7])
        .children(cells)
        .into()
}
fn touch(app: &Daymark, ctx: Ctx<'_>, e: &Event, geometry: Geometry, kind: Handle) -> Border {
    let drag = app.drag.clone();
    let id = e.id;
    let original = e.start;
    let motion = drag.clone();
    let finish = drag.clone();
    let cancel = drag.clone();
    let send = ctx.sender();
    let release = ctx.sender();
    let cursor = match kind {
        Handle::Move => InputSystemCursorShape::SizeAll,
        Handle::AllDay => InputSystemCursorShape::SizeWestEast,
        Handle::End(_) => InputSystemCursorShape::SizeNorthSouth,
    };
    Border::new()
        .background(Color::transparent())
        .capture_pointer_on_press(true)
        .pointer_cursor(cursor)
        .on_pointer_pressed(RoutedCallback::new(move |point| {
            drag.begin(point, id, original, kind)
        }))
        .on_pointer_moved(RoutedCallback::new(move |point: PointerEventInfo| {
            if !point.is_left_button_pressed {
                return false;
            }
            if let Some(msg) = motion.change(point, geometry, false) {
                let _ = send.send(msg);
            }
            true
        }))
        .on_pointer_released(RoutedCallback::new(move |point: PointerEventInfo| {
            if let Some(msg) = finish.change(point, geometry, true) {
                let _ = release.send(msg);
                return true;
            }
            false
        }))
        .on_pointer_canceled(ctx.callback(move |()| {
            cancel.stop();
            Msg::Preview(None)
        }))
}
fn empty_day(app: &Daymark, ctx: Ctx<'_>, day: Date, geometry: Geometry) -> View {
    let begin = app.selection.clone();
    let motion = begin.clone();
    let finish = begin.clone();
    let cancel = begin.clone();
    let double = begin.clone();
    let send = ctx.sender();
    let end = ctx.sender();
    Border::new()
        .background(Color::transparent())
        .capture_pointer_on_press(true)
        .on_pointer_pressed(RoutedCallback::new(move |point| {
            begin.begin(point, day, geometry.hour)
        }))
        .on_pointer_moved(RoutedCallback::new(move |point: PointerEventInfo| {
            if !point.is_left_button_pressed {
                return false;
            }
            if let Some(msg) = motion.change(point, geometry, false) {
                let _ = send.send(msg);
            }
            true
        }))
        .on_pointer_released(RoutedCallback::new(move |point: PointerEventInfo| {
            if let Some(msg) = finish.change(point, geometry, true) {
                let _ = end.send(msg);
                return true;
            }
            false
        }))
        .on_pointer_canceled(ctx.callback(move |()| {
            cancel.stop();
            Msg::RangePreview(None)
        }))
        .on_double_tapped(ctx.callback(move |()| double.double_click(day)))
        .into()
}

fn timeline(app: &Daymark, ctx: &mut ViewContext<Daymark>, p: Palette) -> View {
    let (first, days) = app.range();
    let mut headings = vec![];
    let mut columns = vec![];
    let hour = app.options.hour_height as f64;
    let second = app.secondary();
    let gutter = if second.is_some() { 136. } else { 68. };
    let sender = ctx.sender();
    ctx.use_effect(
        "timeline-scroll",
        (app.mode, app.options.hour_height),
        move || {
            let _ = sender.send(Msg::TimelineReady);
            None
        },
    );
    if app.scrolled {
        let timeline = app.timeline.clone();
        let viewport = app.viewport.clone();
        ctx.use_effect_guard(
            "timeline-offset",
            (app.mode, app.options.hour_height),
            move || {
                timeline.observe_view(move |info| {
                    if info.viewport_height > 0.
                        && info.extent_height > 0.
                        && info.vertical_offset.is_finite()
                    {
                        viewport.set((info.vertical_offset / hour).clamp(0., 24.));
                    }
                })
            },
        );
    }
    let sidebar = left_width(app);
    let geometry = Geometry {
        left: sidebar + gutter,
        right: app.size.width,
        width: ((app.size.width - sidebar - gutter) / days as f64).max(1.),
        top: 140.,
        bottom: app.size.height,
        hour,
    };
    let mut backgrounds: Vec<View> = vec![];
    let mut hours: Vec<View> = vec![];
    let mut last_date = None;
    for h in 0..24 {
        let text = if app.options.twenty_four {
            format!("{h:02}:00")
        } else {
            format!("{} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" })
        };
        if let Some(other) = second {
            let (clock, detail) = crate::app::navigation::secondary_time(
                app.date,
                h,
                app.display,
                other,
                app.options.twenty_four,
            );
            let wall = app.date.and_hms_opt(h, 0, 0).unwrap();
            if let Ok(t) = model::local_time(wall, app.display, false) {
                let day = t.with_timezone(&other).date_naive();
                if Some(day) != last_date {
                    hours.push(
                        label(day.format("%a %-d").to_string(), 10.5, p.subtle)
                            .text_alignment(TextAlignment::Right)
                            .width(64.)
                            .canvas_top((h as f64 * hour - 9.).max(0.) + 15.)
                            .into(),
                    );
                    last_date = Some(day);
                }
            }
            hours.push(
                strong(clock, 11.5, p.main)
                    .width(64.)
                    .text_alignment(TextAlignment::Right)
                    .canvas_top((h as f64 * hour - 9.).max(0.))
                    .tooltip(format!("{}  ·  {detail}", other.name())),
            );
        }
        hours.push(
            label(text, 12., p.subtle)
                .width(58.)
                .canvas_left(gutter - 68.)
                .text_alignment(TextAlignment::Right)
                .canvas_top((h as f64 * hour - 9.).max(0.))
                .into(),
        );
    }
    columns.push(Canvas::new().height(hour * 24.).children(hours).into());
    if let Some(other) = second {
        let name = |z: chrono_tz::Tz| {
            z.name()
                .rsplit('/')
                .next()
                .unwrap_or("UTC")
                .replace('_', " ")
        };
        let zones = Grid::new()
            .columns([L::STAR, L::STAR])
            .children((
                strong(name(other), 11.5, p.main)
                    .text_alignment(TextAlignment::Right)
                    .margin(pad(4., 0.)),
                label(name(app.display), 11.5, p.subtle)
                    .text_alignment(TextAlignment::Right)
                    .margin(pad(6., 0.))
                    .grid_column(1),
            ))
            .vertical_alignment(V::Center)
            .tooltip(format!(
                "Left clock · {} on {}\nRight clock · {}",
                other.name(),
                app.date,
                app.display.name()
            ));
        headings.push(zones);
    }
    let mut all_day: Vec<View> = vec![
        label("All day", 11., p.subtle)
            .vertical_alignment(V::Center)
            .horizontal_alignment(H::Center)
            .into(),
    ];
    let mut has_all_day = false;
    for offset in 0..days {
        let day = first + Span::days(offset as i64);
        let selected = day == app.date;
        let today = day == app.now.date_naive();
        let col = (offset + 1) as i32;
        let name = if days > 1 {
            day.format("%a %-d").to_string()
        } else {
            day.format("%A, %B %-d").to_string()
        };
        let dropping = app
            .preview
            .is_some_and(|to| to.handle == Handle::AllDay && to.start.date() == day);
        let active = if app.preview.is_some_and(|to| to.handle == Handle::AllDay) {
            dropping
        } else {
            selected
        };
        let fg = if active {
            p.on_main
        } else if today {
            p.main
        } else {
            p.ink
        };
        let heading = Button::new()
            .style(ButtonStyle::Subtle)
            .grid_column(col)
            .horizontal_alignment(H::Center)
            .margin(pad(1., 10.))
            .automation_name(&name)
            .padding(0.)
            .content(
                Border::new()
                    .corner_radius(5.)
                    .background(if active { p.main } else { Color::transparent() })
                    .padding(pad(if app.size.width < 1110. { 6. } else { 11. }, 4.))
                    .content(strong(name, 15., fg)),
            )
            .on_click(ctx.message(Msg::Select(day, selected && days > 1)));
        headings.push(heading.into());
        let all = indices(app, day)
            .into_iter()
            .filter(|&i| app.projected[i].all_day)
            .collect::<Vec<_>>();
        if !all.is_empty() {
            has_all_day = true;
            let mut cells = vec![];
            for &i in all.iter().take(2) {
                let e = &app.projected[i];
                let color = app.color(&e.calendar_id);
                let fill = blend(p.paper, color, 0.25);
                let mut gestures: Vec<View> = vec![
                    Border::new().background(fill).corner_radius(4.).into(),
                    Button::new()
                        .style(ButtonStyle::Subtle)
                        .padding(pad(5., 1.))
                        .min_height(0.)
                        .height(22.)
                        .horizontal_alignment(H::Stretch)
                        .content(label(&e.title, 12., readable(p.ink, fill)))
                        .automation_name(&e.title)
                        .on_click(ctx.message(details(e, false)))
                        .into(),
                ];
                if days > 1 && !e.calendar_id.starts_with("remote-") {
                    gestures.push(
                        touch(app, ctx, e, geometry, Handle::AllDay)
                            .tooltip(format!("{}\nAll day · Drag to move", e.title)),
                    );
                }
                cells.push(
                    Grid::new()
                        .children(gestures)
                        .menu(EventMenu::new(ctx, e, false).view()),
                );
            }
            if all.len() > 2 {
                cells.push(
                    subtle(
                        ctx,
                        &format!("+{} more", all.len() - 2),
                        Msg::ScheduleDay(day),
                    )
                    .padding(0.)
                    .into(),
                )
            }
            all_day.push(
                column(1., cells)
                    .grid_column(col)
                    .margin(pad(2., 2.))
                    .into(),
            );
        }
        let paper = if selected {
            blend(
                p.paper,
                p.main,
                if app.options.theme == Theme::Oled {
                    0.035
                } else {
                    0.055
                },
            )
        } else {
            p.paper
        };
        let mut blocks = vec![];
        blocks.push(
            Border::new()
                .border_brush(p.line)
                .border_thickness(Thickness::new(1., 0., 0., 0.))
                .is_hit_test_visible(false)
                .into(),
        );
        blocks.push(empty_day(app, ctx, day, geometry));
        if let Ok(slots) = model::layout(&app.projected, day) {
            // Cap native controls on adversarial calendars, preserving an
            // explicit route to the day's appointments through Agenda.
            for slot in slots.iter().take(250) {
                let event = &app.projected[slot.index];
                let color = app.color(&event.calendar_id);
                let fill = blend(p.paper, color, if p.dark { 0.28 } else { 0.30 });
                let ink = readable(p.ink, fill);
                let start = slot.start * hour / 60.;
                let height =
                    ((slot.end.max(slot.start + 20.).min(1440.) - slot.start) * hour / 60. - 2.)
                        .max(2.);
                let mut children =
                    vec![strong(&event.title, if days >= 4 { 12.5 } else { 14. }, ink).into()];
                if height > 39. {
                    children.push(label(app.clock(event.start.time()), 12., ink).into());
                }
                if days == 1 && height > 58. && !event.location.is_empty() {
                    children.push(label(&event.location, 12., ink).into());
                }
                let text = column(0., children).margin(Thickness::new(
                    6.,
                    if height > 25. { 4. } else { 0. },
                    3.,
                    0.,
                ));
                let badge = Border::new()
                    .background(fill)
                    .border_brush(color)
                    .corner_radius(5.)
                    .border_thickness(Thickness::new(3., 0., 0., 0.))
                    .content(text);
                let content = Button::new()
                    .style(ButtonStyle::Subtle)
                    .automation_name(format!("{}  {}", event.title, span_text(event, app)))
                    .padding(0.)
                    .horizontal_alignment(H::Stretch)
                    .vertical_alignment(V::Top)
                    .horizontal_content_alignment(H::Stretch)
                    .vertical_content_alignment(V::Stretch)
                    .min_width(0.)
                    .min_height(0.)
                    .height(height)
                    .margin(Thickness::new(1., start + 1., 2., 0.))
                    .on_click(ctx.message(details(event, false)))
                    .content(badge)
                    .grid_column(1)
                    .tooltip(format!("{}\n{}", event.title, span_text(event, app)));
                let mut gestures: Vec<View> = vec![content];
                if !event.calendar_id.starts_with("remote-") {
                    if event.start.date() == day {
                        gestures.push(
                            touch(app, ctx, event, geometry, Handle::Move)
                                .grid_column(1)
                                .vertical_alignment(V::Top)
                                .height(height)
                                .margin(Thickness::new(1., start + 1., 2., 0.))
                                .tooltip(format!(
                                    "{}\n{}\nDrag to move",
                                    event.title,
                                    span_text(event, app)
                                )),
                        );
                    }
                    if (event.end - Span::nanoseconds(1)).date() == day && height > 20. {
                        gestures.push(
                            touch(app, ctx, event, geometry, Handle::End(event.end))
                                .grid_column(1)
                                .vertical_alignment(V::Top)
                                .height(6.)
                                .margin(Thickness::new(1., start + height - 5., 2., 0.))
                                .content(
                                    Border::new()
                                        .horizontal_alignment(H::Center)
                                        .vertical_alignment(V::Center)
                                        .height(2.)
                                        .width(15.)
                                        .corner_radius(1.)
                                        .background(blend(fill, ink, 0.42)),
                                )
                                .tooltip("Drag to change the end time"),
                        );
                    }
                }
                blocks.push(
                    Grid::new()
                        .columns([
                            L::Star(slot.column as f64),
                            L::STAR,
                            L::Star((slot.columns - slot.column - 1) as f64),
                        ])
                        .children(gestures)
                        .menu(EventMenu::new(ctx, event, false).view()),
                );
            }
            if slots.len() > 250 {
                blocks.push(
                    subtle(
                        ctx,
                        &format!("{} more", slots.len() - 250),
                        Msg::Mode(Mode::Agenda),
                    )
                    .vertical_alignment(V::Top)
                    .into(),
                )
            }
        }
        if let Some(interval) = app.selecting.filter(|slot| slot.day == day) {
            let stamp = |minute: u32| {
                app.clock(NaiveTime::from_hms_opt(minute / 60 % 24, minute % 60, 0).unwrap())
            };
            let text = format!("{} – {}", stamp(interval.start), stamp(interval.end));
            let top = f64::from(interval.start) * hour / 60.;
            let height = f64::from(interval.end - interval.start) * hour / 60.;
            let fill = Color::argb(57, p.main.r, p.main.g, p.main.b);
            blocks.push(
                Border::new()
                    .is_hit_test_visible(false)
                    .vertical_alignment(V::Top)
                    .margin(Thickness::new(2., top, 2., 0.))
                    .height(height)
                    .background(fill)
                    .border_brush(p.main)
                    .border_thickness(1.5)
                    .corner_radius(5.)
                    .into(),
            );
            blocks.push(
                Border::new()
                    .is_hit_test_visible(false)
                    .vertical_alignment(V::Top)
                    .margin(Thickness::new(2., (top - 23.).max(0.), 2., 0.))
                    .background(p.main)
                    .corner_radius(4.)
                    .padding(pad(5., 2.))
                    .content(strong(text, 12., p.on_main))
                    .into(),
            );
        }
        if let Some(target) = app.preview
            && target.handle != Handle::AllDay
            && target.start.date() == day
        {
            let y = (target.start.hour() as f64 + target.start.minute() as f64 / 60.) * hour;
            let mut text = app.clock(target.start.time());
            if matches!(target.handle, Handle::End(_)) {
                text = format!("Ends {text}");
            }
            blocks.push(
                Border::new()
                    .is_hit_test_visible(false)
                    .vertical_alignment(V::Top)
                    .margin(Thickness::new(2., y, 2., 0.))
                    .background(p.main)
                    .corner_radius(6.)
                    .padding(pad(5., 6.))
                    .content(strong(text, 13., p.on_main))
                    .into(),
            );
        }
        if today {
            let y = (app.now.hour() as f64 + app.now.minute() as f64 / 60.) * hour;
            let line = Grid::new()
                .vertical_alignment(V::Top)
                .is_hit_test_visible(false)
                .margin(Thickness::new(0., (y - 5.).max(0.), 0., 0.))
                .children((
                    Border::new()
                        .background(p.main)
                        .height(2.)
                        .vertical_alignment(V::Center),
                    dot(p.main).horizontal_alignment(H::Left),
                ));
            blocks.push(line.into());
        }
        backgrounds.push(
            Border::new()
                .background(paper)
                .grid_column(col)
                .is_hit_test_visible(false)
                .into(),
        );
        columns.push(
            Grid::new()
                .grid_column(col)
                .height(hour * 24.)
                .children(blocks)
                .into(),
        );
    }
    let lengths =
        || std::iter::once(L::Pixel(gutter)).chain(std::iter::repeat_n(L::STAR, days as usize));
    // Draw each horizontal rule once across every day, between the day
    // backgrounds and the event controls.
    for h in 0..24 {
        backgrounds.push(
            Border::new()
                .background(p.line)
                .height(1.)
                .is_hit_test_visible(false)
                .vertical_alignment(V::Top)
                .margin(Thickness::new(0., f64::from(h) * hour, 0., 0.))
                .grid_column(1)
                .grid_column_span(days as i32)
                .into(),
        );
    }
    backgrounds.extend(columns);
    let grid = Grid::new().columns(lengths()).children(backgrounds);
    let view = ScrollView::new()
        .element_ref(&app.timeline)
        .grid_row(2)
        .content_orientation(ScrollingContentOrientation::Vertical)
        .content(grid);
    let all_day = if has_all_day { all_day } else { vec![] };
    Grid::new()
        .rows([L::Auto, L::Auto, L::STAR])
        .children((
            Grid::new().columns(lengths()).children(headings),
            Grid::new().grid_row(1).columns(lengths()).children(all_day),
            view,
        ))
        .into()
}
fn year(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let (first, total) = app.range();
    let mut counts = [0i32; 367];
    // Compute the number of appointments touching each civil date in one
    // pass. Avoid 366 scans of a large calendar or expanding every long span.
    for e in &app.projected {
        let index = |d: Date| (d - first).num_days().clamp(0, total.into()) as usize;
        let start = index(e.start.date());
        let end = index((e.end - Span::nanoseconds(1)).date().max(e.start.date()) + Span::days(1));
        if start < end {
            counts[start] += 1;
            counts[end] -= 1;
        }
    }
    for i in 1..counts.len() {
        counts[i] += counts[i - 1];
    }
    let columns = if main_width(app) >= 1040. {
        4
    } else if main_width(app) >= 760. {
        3
    } else {
        2
    };
    let mut months: Vec<View> = Vec::with_capacity(12);
    for i in 0..12 {
        let day = first.with_month((i + 1) as u32).unwrap();
        let start = crate::app::navigation::first_weekday(day, app.options.first_day);
        let caption = day.format("%B").to_string();
        let mut cells: Vec<View> = vec![];
        let mut occupied = 0;
        for k in 0..7 {
            let letter = (start + Span::days(k)).format("%a").to_string();
            cells.push(
                strong(&letter[..1], 11.5, p.subtle)
                    .text_alignment(TextAlignment::Center)
                    .grid_column(k as i32)
                    .into(),
            );
        }
        for n in 0..42 {
            let current = start + Span::days(n);
            if current.month() != day.month() {
                continue;
            }
            let events = counts[(current - first).num_days() as usize];
            occupied += i32::from(events > 0);
            let highlight = current == app.now.date_naive();
            let selected = current == app.date;
            let fill = if highlight {
                p.main
            } else if selected {
                p.tint
            } else {
                Color::transparent()
            };
            let ink = if highlight {
                p.on_main
            } else if events > 0 {
                p.main
            } else {
                p.subtle
            };
            let title = current.day().to_string();
            let text = if events > 0 || highlight || selected {
                strong(title, 12.5, ink)
            } else {
                label(title, 12.5, ink)
            };
            let cell = Border::new()
                .background(fill)
                .corner_radius(6.)
                .margin(pad(1., 1.))
                .height(22.)
                .content(
                    text.text_alignment(TextAlignment::Center)
                        .vertical_alignment(V::Center),
                )
                .grid_column(n as i32 % 7)
                .grid_row(1 + n as i32 / 7);
            cells.push(cell.into());
        }
        let header = Grid::new()
            .columns([L::STAR, L::Auto])
            .column_spacing(3.)
            .children((
                label(
                    &caption,
                    if main_width(app) >= 950. { 22. } else { 18. },
                    p.ink,
                )
                .font_family("Georgia"),
                label(format!("{occupied} with events"), 11.5, p.subtle)
                    .vertical_alignment(V::Center)
                    .grid_column(1),
            ));
        let numbers = Grid::new()
            .rows(std::iter::repeat_n(L::Pixel(24.), 7))
            .columns([L::STAR; 7])
            .children(cells);
        let selected = app.date.month() == day.month();
        let tile = Button::new()
            .style(ButtonStyle::Subtle)
            .horizontal_alignment(H::Stretch)
            .horizontal_content_alignment(H::Stretch)
            .padding(0.)
            .automation_name(format!(
                "Open {caption} {}  ·  {occupied} days with events",
                day.year()
            ))
            .grid_row(i / columns)
            .grid_column(i % columns)
            .content(
                Border::new()
                    .corner_radius(9.)
                    .border_thickness(if selected { 2. } else { 1. })
                    .border_brush(if selected { p.main } else { p.line })
                    .padding(pad(11., 10.))
                    .content(column(8., (header, numbers))),
            )
            .on_click(ctx.message(Msg::OpenMonth(if selected { app.date } else { day })));
        months.push(tile.into());
    }
    ScrollViewer::new()
        .content(
            Grid::new()
                .margin(pad(18., 12.))
                .column_spacing(12.)
                .row_spacing(12.)
                .columns(std::iter::repeat_n(L::STAR, columns as usize))
                .rows(std::iter::repeat_n(L::Auto, 12 / columns as usize))
                .children(months),
        )
        .into()
}
