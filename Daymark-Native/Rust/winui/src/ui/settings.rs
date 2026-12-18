use super::*;

fn palettes(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let colors = theme::THEMES
        .iter()
        .enumerate()
        .map(|(i, &(theme, title, tagline))| {
            let v = theme.palette(app.scheme, app.options.accent, app.options.custom_dark);
            let selected = app.options.theme == theme;
            Button::new()
                .style(ButtonStyle::Subtle)
                .padding(0.)
                .horizontal_alignment(H::Stretch)
                .horizontal_content_alignment(H::Stretch)
                .automation_name(format!(
                    "{title} theme{}",
                    if selected { ", selected" } else { "" }
                ))
                .grid_row((i / 2) as i32)
                .grid_column((i % 2) as i32)
                .on_click(ctx.message(Msg::Theme(theme)))
                .content(
                    Border::new()
                        .padding(pad(16., 11.))
                        .corner_radius(8.)
                        .background(v.margin)
                        .border_brush(if selected { p.main } else { p.line })
                        .border_thickness(if selected { 2. } else { 1. })
                        .content(
                            Grid::new()
                                .columns([L::Auto, L::STAR, L::Auto])
                                .column_spacing(12.)
                                .children((
                                    Border::new()
                                        .background(v.main)
                                        .width(31.)
                                        .height(31.)
                                        .corner_radius(16.)
                                        .content(glyph(
                                            if selected { "\u{e73e}" } else { "" },
                                            15.,
                                            v.on_main,
                                        )),
                                    column(
                                        1.,
                                        (strong(title, 15., v.ink), label(tagline, 12., v.subtle)),
                                    )
                                    .grid_column(1),
                                    row(4., (dot(v.colors[1]), dot(v.colors[0]), dot(v.colors[3])))
                                        .grid_column(2),
                                )),
                        ),
                )
                .into()
        })
        .collect::<Vec<View>>();
    Grid::new()
        .columns([L::STAR; 2])
        .rows([L::Auto; 4])
        .row_spacing(6.)
        .column_spacing(9.)
        .children(colors)
        .into()
}
fn settings(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let o = &app.options;
    let mut items = vec![
        row(
            7.,
            (
                plain(ctx, "Accounts", Msg::Page(Page::Accounts)),
                plain(ctx, "Calendars", Msg::Page(Page::Calendars)),
                plain(ctx, "Import & backup", Msg::Page(Page::Backup)),
                plain(ctx, "Quick Add", Msg::Page(Page::Quick)),
            ),
        )
        .into(),
        heading("Appearance", p).into(),
        palettes(app, ctx, p),
    ];
    if app.options.theme == Theme::Custom {
        let picker = ColorPicker::new()
            .color(rgb(o.accent))
            .is_alpha_enabled(false)
            .is_hex_input_visible(true)
            .is_color_slider_visible(true)
            .is_color_channel_text_input_visible(false)
            .on_color_changed(ctx.callback(|c| Msg::Custom(theme::hex(c))));
        items.push(Grid::new().columns([L::Auto,L::STAR]).column_spacing(26.).children((picker,
            column(12.,(heading(format!("Accent  #{:06X}",o.accent),p),flag(ctx,"Use a dark background",o.custom_dark,Msg::Dark),
                body("Choose any accent. Daymark adjusts text and surfaces for legibility.",p))).grid_column(1))).into());
    }
    items.push(heading("Calendar display", p).into());
    items.push(
        row(
            25.,
            (
                flag(ctx, "24-hour clock", o.twenty_four, Msg::Clock),
                flag(ctx, "Reduce motion", o.reduced, Msg::Reduced),
                flag(ctx, "Reminders", o.reminders, Msg::Reminder),
            ),
        )
        .into(),
    );
    items.push(
        flag(
            ctx,
            "Use counts and colors in Month view",
            o.month_overview,
            Msg::MonthOverview,
        )
        .into(),
    );
    items.push(
        row(
            10.,
            (
                plain(ctx, "Reminders", Msg::Page(Page::Reminders)),
                plain(ctx, "Tasks", Msg::Page(Page::Tasks)),
                plain(ctx, "Undo", Msg::Undo(false)).is_enabled(app.library.can_undo()),
                plain(ctx, "Redo", Msg::Undo(true)).is_enabled(app.library.can_redo()),
            ),
        )
        .into(),
    );
    if !app.owners.is_empty() {
        items.push(body("To enable alerts for a downloaded calendar, open Reminders and choose the calendar.",p).into());
    }
    items.push(heading("When I close Daymark", p).into());
    items.push(
        row(
            12.,
            (
                ComboBox::new()
                    .automation_name("When I close Daymark")
                    .is_enabled(app.hooked)
                    .items_source(CloseMode::ALL.map(CloseMode::name))
                    .selected_index(CloseMode::ALL.iter().position(|mode| *mode == o.close))
                    .on_selection_changed(ctx.callback(|i: Option<usize>| {
                        Msg::CloseSetting(
                            i.and_then(|i| CloseMode::ALL.get(i).copied())
                                .unwrap_or_default(),
                        )
                    })),
                subtle(ctx, "Quit now", Msg::Quit),
            ),
        )
        .into(),
    );
    items.push(body("In the tray, Daymark keeps checking reminders and refreshing connected calendars. Open it again from the tray icon or launch Daymark. Quitting stops all background work.",p).into());
    items.push(
        row(
            12.,
            (
                ComboBox::new()
                    .header("Start the week on")
                    .automation_name("Start the week on")
                    .items_source([
                        "Monday",
                        "Tuesday",
                        "Wednesday",
                        "Thursday",
                        "Friday",
                        "Saturday",
                        "Sunday",
                    ])
                    .selected_index(o.first_day as usize)
                    .on_selection_changed(
                        ctx.callback(|i: Option<usize>| Msg::FirstDay(i.unwrap_or(0) as u8)),
                    ),
                ComboBox::new()
                    .header("Multi-day view")
                    .automation_name("Multi-day view")
                    .items_source(["2 days", "3 days", "4 days", "5 days", "6 days", "7 days"])
                    .selected_index(usize::from(o.multi_days - 2))
                    .on_selection_changed(
                        ctx.callback(|i: Option<usize>| Msg::Days(i.unwrap_or(1) as u8 + 2)),
                    ),
            ),
        )
        .into(),
    );
    items.push(heading("Time zones", p).into());
    items.push(
        body(
            format!(
                "Displaying {}. Leave this field blank to follow the PC’s time zone.",
                app.display.name()
            ),
            p,
        )
        .into(),
    );
    items.push(
        Grid::new()
            .columns([L::STAR, L::STAR])
            .column_spacing(10.)
            .children((
                zone_picker(ctx, "Calendar time zone", &app.zone_input, Msg::Zone),
                zone_picker(
                    ctx,
                    "Second time zone",
                    &app.secondary_input,
                    Msg::Secondary,
                )
                .grid_column(1),
            ))
            .into(),
    );
    items.push(
        row(
            9.,
            (
                action(ctx, "Apply time zones", Msg::ApplyZone, p),
                plain(ctx, "Use device", Msg::Zone(String::new())),
                plain(ctx, "Clear second zone", Msg::Secondary(String::new())),
            ),
        )
        .into(),
    );
    items.push(body("Type a city such as Chicago or London and select a time zone. The extra clock follows the selected date in Day and Week views. Event details use the exact dates.",p).into());
    items.push(
        row(
            16.,
            (
                ComboBox::new()
                    .header("New event length")
                    .items_source([
                        "15 minutes",
                        "30 minutes",
                        "45 minutes",
                        "60 minutes",
                        "90 minutes",
                        "120 minutes",
                    ])
                    .selected_index(
                        [15, 30, 45, 60, 90, 120]
                            .iter()
                            .position(|n| *n == o.duration),
                    )
                    .on_selection_changed(ctx.callback(|i: Option<usize>| {
                        Msg::Duration(*[15, 30, 45, 60, 90, 120].get(i.unwrap_or(3)).unwrap_or(&60))
                    })),
                ComboBox::new()
                    .header("Timeline density")
                    .items_source(["Compact", "Standard", "Spacious"])
                    .selected_index([44, 60, 80].iter().position(|n| *n == o.hour_height))
                    .on_selection_changed(ctx.callback(|i: Option<usize>| {
                        Msg::Scale(*[44, 60, 80].get(i.unwrap_or(1)).unwrap_or(&60))
                    })),
            ),
        )
        .into(),
    );
    const REMINDERS: [Option<i32>; 8] = [
        None,
        Some(0),
        Some(5),
        Some(10),
        Some(15),
        Some(30),
        Some(60),
        Some(1440),
    ];
    items.push(
        ComboBox::new()
            .header("Reminder for new local events")
            .automation_name("Reminder for new local events")
            .items_source([
                "None",
                "At start",
                "5 minutes before",
                "10 minutes before",
                "15 minutes before",
                "30 minutes before",
                "1 hour before",
                "1 day before",
            ])
            .selected_index(REMINDERS.iter().position(|n| *n == o.default_reminder))
            .on_selection_changed(ctx.callback(|i: Option<usize>| {
                Msg::DefaultReminder(i.and_then(|n| REMINDERS.get(n).copied().flatten()))
            }))
            .into(),
    );
    items.push(rule(p).into());
    items.push(heading("Keyboard shortcuts", p).into());
    items.push(body("Ctrl+1–4 changes views. Ctrl+5, 6 or 7 shows Work Week, multiple days or Year. Ctrl+Left and Ctrl+Right move through time. Ctrl+T returns to today. Ctrl+N creates an event. Ctrl+Q opens Quick Add. Ctrl+G jumps to a date. Ctrl+F searches. Ctrl+R refreshes accounts. Ctrl+P finds time. Ctrl+Shift+T opens Tasks. Ctrl+Z and Ctrl+Y undo and redo local changes. Esc returns to the calendar.",p).into());
    items.push(plain(ctx, "Getting started", Msg::Page(Page::Welcome)).into());
    items.push(heading("About Daymark", p).into());
    items.push(
        body(
            format!(
                "Version {}   ·   Rust and WinUI 3   ·   {}   ·   {}",
                env!("CARGO_PKG_VERSION"),
                option_env!("DAYMARK_COMMIT").unwrap_or("Local build"),
                if app.profile.demo {
                    "Sample profile"
                } else {
                    "Windows profile"
                }
            ),
            p,
        )
        .into(),
    );
    panel(ctx, p, "Settings", Page::Calendar, items)
}
fn calendars(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let local = &app.library.doc.calendars;
    let edit = &app.calendar_edit;
    let mut items = vec![
        row(
            10.,
            (
                plain(ctx, "Accounts", Msg::Page(Page::Accounts)),
                plain(ctx, "Add calendar", Msg::ChangeCalendar(usize::MAX)),
            ),
        )
        .into(),
        heading("Visible calendars", p).into(),
    ];
    for cal in &app.calendars {
        let id = cal.id.clone();
        let mut row_items = vec![
            dot(p.color(&cal.color)).into(),
            check(
                ctx,
                &app.calendar_label(&id),
                !app.options.hidden.contains(&id),
                move |b| Msg::ToggleCalendar(id.clone(), b),
            )
            .grid_column(1)
            .into(),
        ];
        if let Some(i) = local.iter().position(|c| c.id == cal.id) {
            row_items.push(
                subtle(ctx, "Edit", Msg::ChangeCalendar(i))
                    .grid_column(2)
                    .into(),
            );
        } else {
            row_items.push(label("Read only", 13., p.subtle).grid_column(2).into());
        }
        items.push(
            Grid::new()
                .columns([L::Auto, L::STAR, L::Auto])
                .column_spacing(12.)
                .children(row_items)
                .into(),
        );
    }
    items.push(rule(p).into());
    items.push(
        heading(
            if edit.id.is_empty() {
                "New local calendar"
            } else {
                "Edit calendar"
            },
            p,
        )
        .into(),
    );
    items.push(
        Grid::new()
            .columns([L::STAR, L::Auto, L::Auto])
            .column_spacing(12.)
            .children((
                input(ctx, "Calendar name", &edit.name, Msg::CalendarName),
                ComboBox::new()
                    .grid_column(1)
                    .automation_name("Calendar color")
                    .items_source(model::COLORS)
                    .selected_index(model::COLORS.iter().position(|s| *s == edit.color))
                    .on_selection_changed(
                        ctx.callback(|i: Option<usize>| Msg::CalendarColor(i.unwrap_or(0))),
                    ),
                action(ctx, "Save", Msg::SaveCalendar, p).grid_column(2),
            ))
            .into(),
    );
    if !edit.id.is_empty() {
        items.push(
            subtle(
                ctx,
                "Remove empty calendar…",
                Msg::Ask(Confirm::DeleteCalendar(edit.id.clone())),
            )
            .into(),
        );
    }
    items.push(
        ComboBox::new()
            .header("Default for new events")
            .items_source(local.iter().map(|c| c.name.clone()))
            .selected_index(local.iter().position(|c| c.id == app.options.calendar))
            .on_selection_changed(
                ctx.callback(|i: Option<usize>| Msg::DefaultCalendar(i.unwrap_or_default())),
            )
            .into(),
    );
    items.push(heading("Calendar sets", p).into());
    items.push(body("Group visible calendars, the default calendar and a task list. Switch between groups from the sidebar.",p).into());
    items.push(planning::agenda_choices(app, ctx));
    items.push(
        Grid::new()
            .columns([L::STAR, L::Auto, L::Auto])
            .column_spacing(10.)
            .children((
                input(ctx, "New set name", &app.set_name, Msg::SetName),
                plain(ctx, "Save set", Msg::SaveSet).grid_column(1),
                plain(ctx, "Show all", Msg::ActivateSet(None)).grid_column(2),
            ))
            .into(),
    );
    for (i, set) in app.options.sets.iter().enumerate() {
        items.push(
            row(
                12.,
                (
                    plain(ctx, &set.name, Msg::ActivateSet(Some(i))),
                    subtle(ctx, "Remove…", Msg::Ask(Confirm::DeleteSet(i))),
                ),
            )
            .into(),
        );
    }
    panel(ctx, p, "Calendars", Page::Calendar, items)
}
pub fn page(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    match app.page{
        Page::Settings=>settings(app,ctx,p),
        Page::Calendars=>calendars(app,ctx,p),
        _=>panel(ctx,p,"Import and backup",Page::Settings,vec![
            plain(ctx,"Import from other apps…",Msg::Page(Page::Migration)).into(),
            heading("Local profile",p).into(),
            body("Keep local calendars, tasks and named sets together. This JSON file contains private event data. Connected calendars, sign-ins and background settings stay on this PC.",p).into(),
            check(ctx,"Include appearance, time zones, work hours and event defaults",app.include_preferences,Msg::IncludePreferences).into(),
            row(8.,(action(ctx,"Save profile…",Msg::File(FileKind::SaveProfile),p),plain(ctx,"Review profile…",Msg::File(FileKind::ReadProfile)))).into(),
            rule(p).into(),heading("Calendar-only backup",p).into(),body("Save local calendars, tasks, repeat rules, exceptions and reminders in one JSON file. Connected calendars, settings and sign-in details stay separate.",p).into(),
            row(8.,(action(ctx,"Save backup…",Msg::File(FileKind::SaveBackup),p),plain(ctx,"Review backup…",Msg::File(FileKind::ReadBackup)))).into(),
            heading("From Daymark 0.15",p).into(),body("Save a backup in the old Windows app, then review that file here. This app uses a separate profile and leaves the previous installation untouched.",p).into(),
            rule(p).into(),heading("iCalendar files",p).into(),
            body(format!("Import compatible .ics appointments into {}. Choose a calendar and dates to export local appointments. Use JSON to keep repeat rules, tasks and reminders.",app.calendar_name(&app.default_calendar())),p).into(),
            row(10.,(plain(ctx,"Review .ics file…",Msg::File(FileKind::ReadIcs)),plain(ctx,"Export .ics…",Msg::Page(Page::Export)))).into()
        ])
    }
}
pub(super) fn zone_picker(
    ctx: Ctx<'_>,
    name: &str,
    value: &str,
    msg: impl Fn(String) -> Msg + Copy + 'static,
) -> AutoSuggestBox {
    let needle = value.trim().to_lowercase().replace(' ', "_");
    let suggestions = chrono_tz::TZ_VARIANTS
        .iter()
        .map(|z| z.name())
        .filter(|z| !needle.is_empty() && z.to_lowercase().contains(&needle))
        .take(16)
        .collect::<Vec<_>>();
    AutoSuggestBox::new()
        .header(name)
        .automation_name(name)
        .placeholder_text("City or time zone")
        .items_source(suggestions)
        .text(value)
        .on_text_changed(ctx.callback(move |s: Rc<str>| msg(s.to_string())))
        .on_suggestion_chosen(ctx.callback(move |s: Rc<str>| msg(s.to_string())))
}
