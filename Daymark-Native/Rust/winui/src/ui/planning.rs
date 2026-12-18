use super::*;
use crate::app::planning::{TaskView, list_name};
use daymark_calendar::planning::Slot;

fn list_picker(
    app: &Daymark,
    ctx: Ctx<'_>,
    value: &Option<String>,
    title: &str,
    agenda: bool,
) -> ComboBox {
    let lists = app.task_lists();
    let selected = lists
        .iter()
        .position(|s| Some(s) == value.as_ref())
        .map_or(0, |i| i + 1);
    ComboBox::new()
        .header(title)
        .automation_name(title)
        .horizontal_alignment(H::Stretch)
        .items_source(std::iter::once("All lists").chain(lists.iter().map(|s| list_name(s))))
        .selected_index(selected)
        .on_selection_changed(ctx.callback(move |i: Option<usize>| {
            let name = i
                .and_then(|n| n.checked_sub(1))
                .and_then(|n| lists.get(n))
                .cloned();
            Msg::Plan(if agenda {
                Plan::AgendaList(name)
            } else {
                Plan::List(name)
            })
        }))
}

pub fn agenda_choices(app: &Daymark, ctx: Ctx<'_>) -> View {
    Grid::new()
        .columns([L::STAR, L::STAR])
        .column_spacing(12.)
        .children((
            check(ctx, "Show due tasks", app.options.show_tasks, |v| {
                Msg::Plan(Plan::Show(v))
            })
            .vertical_alignment(V::Bottom),
            list_picker(app, ctx, &app.options.task_list, "Tasks in schedule", true)
                .grid_column(1)
                .is_enabled(app.options.show_tasks),
        ))
        .into()
}
pub fn task_fields(app: &Daymark, ctx: Ctx<'_>) -> View {
    let lists = app.task_lists();
    let selected = lists.iter().position(|s| s == &app.task.list);
    let names = lists
        .iter()
        .map(|s| list_name(s).to_string())
        .collect::<Vec<_>>();
    Grid::new()
        .columns([L::STAR, L::STAR, L::STAR])
        .column_spacing(12.)
        .children((
            ComboBox::new()
                .header("Move to list")
                .automation_name("Move to list")
                .items_source(names)
                .placeholder_text("New list")
                .selected_index(selected)
                .horizontal_alignment(H::Stretch)
                .on_selection_changed(ctx.callback(move |i: Option<usize>| {
                    Msg::Plan(Plan::Assign(
                        i.and_then(|n| lists.get(n)).cloned().unwrap_or_default(),
                    ))
                })),
            field(ctx, "List name", &app.task.list, |s| {
                Msg::Plan(Plan::Assign(s))
            })
            .placeholder_text("Inbox")
            .grid_column(1),
            field(ctx, "Estimate (minutes)", &app.tasks.estimate, |s| {
                Msg::Plan(Plan::Estimate(s))
            })
            .placeholder_text(format!("Default · {}", app.options.duration))
            .grid_column(2),
        ))
        .into()
}

struct TaskRow {
    title: String,
    detail: String,
    done: bool,
    overdue: bool,
    mark: Callback<Option<bool>>,
    edit: Callback<()>,
    block: Option<Callback<()>>,
    schedule: Callback<()>,
    find: Callback<()>,
}
impl TaskRow {
    fn new(app: &Daymark, ctx: Ctx<'_>, task: &Task) -> Self {
        let id = task.id;
        let overdue = !task.is_completed && task.due_date.is_some_and(|d| d < app.now.date_naive());
        let date = task
            .due_date
            .map(|d| {
                if d == app.now.date_naive() {
                    "Today".into()
                } else {
                    d.format("%a, %b %-d, %Y").to_string()
                }
            })
            .unwrap_or_else(|| "No due date".into());
        let mut detail = vec![
            list_name(&task.list).to_string(),
            if overdue {
                format!("Overdue · {date}")
            } else {
                date
            },
        ];
        if task.is_important {
            detail.push("Important".into());
        }
        if let Some(length) = task.estimate_minutes {
            detail.push(format!("{length} min"));
        }
        Self {
            title: task.title.clone(),
            detail: detail.join("   ·   "),
            done: task.is_completed,
            overdue,
            mark: ctx.callback(move |v: Option<bool>| Msg::TaskDone(id, v.unwrap_or_default())),
            edit: ctx.message(Msg::EditTask(id)),
            block: task
                .scheduled_event_id
                .map(|id| ctx.message(Msg::Plan(Plan::Block(id)))),
            schedule: ctx.message(Msg::ScheduleTask(id)),
            find: ctx.message(Msg::Plan(Plan::Find(Some(id)))),
        }
    }
    fn view(&self, p: Palette) -> View {
        let button = |name: &str, click: &Callback<()>| {
            Button::new()
                .automation_name(format!("{name}  {}", self.title))
                .content(name)
                .on_click(click.clone())
        };
        let mut actions = vec![button("Edit", &self.edit).style(ButtonStyle::Subtle).into()];
        if let Some(open) = &self.block {
            actions.push(button("Show block", open).into());
        } else if !self.done {
            actions.push(button("Schedule", &self.schedule).into());
            actions.push(button("Find time", &self.find).into());
        }
        let mark = CheckBox::new()
            .is_checked(self.done)
            .automation_name(&self.title)
            .content(
                label(&self.title, 15., if self.done { p.subtle } else { p.ink })
                    .text_wrapping(TextWrapping::Wrap)
                    .max_lines(3),
            )
            .on_is_checked_changed(self.mark.clone());
        let detail = label(
            &self.detail,
            12.5,
            if self.overdue { p.alert } else { p.subtle },
        )
        .text_wrapping(TextWrapping::Wrap)
        .margin(Thickness::new(32., 0., 5., 0.));
        Grid::new()
            .columns([L::STAR, L::Auto])
            .margin(pad(0., 8.))
            .children((column(1., (mark, detail)), row(6., actions).grid_column(1)))
            .into()
    }
}
pub fn tasks(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let tasks = app.visible_tasks();
    let count = tasks.len();
    let open = tasks.iter().filter(|t| !t.is_completed).count();
    let unscheduled = tasks
        .iter()
        .filter(|t| !t.is_completed && t.scheduled_event_id.is_none())
        .map(|t| {
            t.estimate_minutes
                .map(i64::from)
                .unwrap_or(app.options.duration)
        })
        .sum::<i64>();
    let stats = if open == 0 {
        format!("{count} shown")
    } else {
        format!(
            "{open} open   ·   {}h {}m without a time block",
            unscheduled / 60,
            unscheduled % 60
        )
    };
    let mut rows =
        vec![
            row(
                10.,
                (
                    action(ctx, "+   New task", Msg::NewTask, p),
                    plain(ctx, "Find time", Msg::Plan(Plan::Find(None))),
                    body(stats, p).vertical_alignment(V::Center),
                ),
            )
            .into(),
            Grid::new()
                .columns([L::STAR, L::STAR, L::Star(1.35)])
                .column_spacing(12.)
                .children((
                    ComboBox::new()
                        .header("Show")
                        .automation_name("Show tasks")
                        .horizontal_alignment(H::Stretch)
                        .items_source(TaskView::ALL.map(TaskView::name))
                        .selected_index(TaskView::ALL.iter().position(|v| *v == app.tasks.view))
                        .on_selection_changed(ctx.callback(|i: Option<usize>| {
                            Msg::Plan(Plan::View(i.unwrap_or_default()))
                        })),
                    list_picker(app, ctx, &app.tasks.list, "List", false).grid_column(1),
                    field(ctx, "Search tasks", &app.tasks.text, |s| {
                        Msg::Plan(Plan::Text(s))
                    })
                    .placeholder_text("Title or notes")
                    .grid_column(2),
                ))
                .into(),
            rule(p).into(),
        ];
    if tasks.is_empty() {
        rows.push(
            body(
                if app.library.doc.tasks.is_empty() {
                    "Create a task and schedule a time block when you’re ready."
                } else {
                    "No tasks match these filters."
                },
                p,
            )
            .into(),
        );
    } else {
        let items = tasks
            .into_iter()
            .map(|t| TaskRow::new(app, ctx, t))
            .collect();
        rows.push(repeated(items, move |item| item.view(p)).into());
    }
    panel(ctx, p, "Tasks", Page::Calendar, rows)
}

pub fn finder(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let plan = &app.plan;
    let mut rows = vec![];
    let task = plan
        .task
        .and_then(|id| app.library.doc.tasks.iter().find(|t| t.id == id));
    if let Some(task) = task {
        rows.push(
            heading(&task.title, p)
                .text_wrapping(TextWrapping::Wrap)
                .into(),
        );
        if let Some(day) = task.due_date {
            rows.push(
                body(
                    format!(
                        "Due {}. Scheduling a block keeps this deadline.",
                        day.format("%a, %b %-d, %Y")
                    ),
                    p,
                )
                .into(),
            );
        }
    }
    rows.push(body(format!("Find openings over seven days in {}. Choose a time to review it before saving a local event.",app.display.name()),p).into());
    rows.push(
        Grid::new()
            .columns([L::STAR, L::Star(0.8), L::Auto])
            .column_spacing(12.)
            .children((
                dates::picker(ctx, "Starting on", &plan.first, app.reminder_zone, |s| {
                    Msg::Plan(Plan::From(s))
                }),
                field(ctx, "Minutes", &plan.length, |s| Msg::Plan(Plan::Length(s))).grid_column(1),
                action(ctx, "Find time", Msg::Plan(Plan::Search), p)
                    .vertical_alignment(V::Bottom)
                    .grid_column(2),
            ))
            .into(),
    );
    let h = &plan.hours;
    let included = app
        .calendars
        .iter()
        .filter(|c| !plan.excluded.contains(&c.id))
        .count();
    rows.push(
        row(
            12.,
            (
                plain(
                    ctx,
                    if plan.advanced {
                        "Hide options"
                    } else {
                        "Options"
                    },
                    Msg::Plan(Plan::More(!plan.advanced)),
                ),
                body(
                    format!(
                        "{} – {}   ·   {}   ·   {} of {} calendars",
                        h.from,
                        h.until,
                        if h.weekend { "Daily" } else { "Weekdays" },
                        included,
                        app.calendars.len()
                    ),
                    p,
                )
                .vertical_alignment(V::Center),
            ),
        )
        .into(),
    );
    if plan.advanced {
        rows.push(
            Grid::new()
                .columns([L::STAR, L::STAR])
                .column_spacing(12.)
                .children((
                    field(ctx, "Work starts", &h.from, |s| Msg::Plan(Plan::Start(s))),
                    field(ctx, "Work ends", &h.until, |s| Msg::Plan(Plan::End(s))).grid_column(1),
                ))
                .into(),
        );
        rows.push(
            row(
                15.,
                (
                    check(ctx, "Include weekends", h.weekend, |b| {
                        Msg::Plan(Plan::Weekend(b))
                    }),
                    check(ctx, "All-day events block time", h.all_day_busy, |b| {
                        Msg::Plan(Plan::AllDay(b))
                    }),
                ),
            )
            .into(),
        );
        rows.push(plain(ctx, "Save working hours", Msg::Plan(Plan::Remember)).into());
        rows.push(heading("Check these calendars", p).into());
        rows.push(body("Visible calendars start checked. Changing this selection affects only this search. Events marked free are always skipped.",p).into());
        for cal in &app.calendars {
            let id = cal.id.clone();
            rows.push(
                check(
                    ctx,
                    &app.calendar_label(&id),
                    !plan.excluded.contains(&id),
                    move |b| Msg::Plan(Plan::Choose(id.clone(), b)),
                )
                .into(),
            );
        }
    }
    if plan.ready {
        rows.push(rule(p).into());
        if plan.stale {
            rows.push(body("Some connected calendars have not updated recently. Refresh them before relying on these times.",p).foreground(p.alert).into());
        }
        if plan.slots.is_empty() {
            rows.push(body("No openings fit this week. Try a different start date, shorter length or wider working hours.",p).into());
        }
        let due = task.and_then(|t| t.due_date);
        // Use several columns on desktop. Keep the full date in the
        // accessible name, and expose only the visible native controls.
        let available = super::main_width(app) - 85.;
        let width = (available.min(806.) / 186.).floor().clamp(1., 4.) as usize;
        let mut items = Vec::new();
        for day in plan.slots.chunk_by(|a, b| a.start.date() == b.start.date()) {
            let date = day[0].start.date();
            let late = due.is_some_and(|d| d < date);
            let name = date.format("%A, %B %-d").to_string();
            items.push(Suggestion::Day(
                if late {
                    format!("{name}   ·   After deadline")
                } else {
                    name
                },
                late,
            ));
            for line in day.chunks(width) {
                let mut times = Vec::new();
                for &Slot { start, end } in line {
                    let title = format!("{} – {}", app.clock(start.time()), app.clock(end.time()));
                    let name = format!("Review {}  {title}", start.format("%A, %B %-d"));
                    times.push((title, name, ctx.message(Msg::Plan(Plan::Book(start)))));
                }
                items.push(Suggestion::Times(times));
            }
        }
        if !items.is_empty() {
            rows.push(
                repeated(items, move |item| match item {
                    Suggestion::Day(day, late) => heading(day, p)
                        .foreground(if *late { p.alert } else { p.ink })
                        .margin(pad(0., 9.))
                        .into(),
                    Suggestion::Times(times) => {
                        let buttons = times
                            .iter()
                            .enumerate()
                            .map(|(i, (title, name, cb))| {
                                Button::new()
                                    .style(ButtonStyle::Subtle)
                                    .background(p.tint)
                                    .automation_name(name)
                                    .grid_column(i as i32)
                                    .horizontal_alignment(H::Stretch)
                                    .padding(pad(4., 8.))
                                    .content(strong(title, 13.5, p.ink))
                                    .on_click(cb.clone())
                                    .into()
                            })
                            .collect::<Vec<View>>();
                        Grid::new()
                            .columns(std::iter::repeat_n(L::STAR, width))
                            .column_spacing(8.)
                            .margin(pad(0., 3.))
                            .children(buttons)
                            .into()
                    }
                })
                .into(),
            );
        }
    } else {
        rows.push(body("Select Find time to update suggestions.", p).into());
    }
    panel(
        ctx,
        p,
        "Find time",
        plan.back.unwrap_or(Page::Calendar),
        rows,
    )
}
enum Suggestion {
    Day(String, bool),
    Times(Vec<(String, String, Callback<()>)>),
}
