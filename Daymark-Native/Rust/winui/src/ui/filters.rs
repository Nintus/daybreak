use super::*;
use crate::app::filters::{Filter, Filters};
use daymark_calendar::search::{Field as Part, Query};

fn choices(app: &Daymark, ctx: Ctx<'_>, filters: &Filters, export: bool) -> ComboBox {
    let visible: Vec<_> = if export {
        app.library.doc.calendars.iter().collect()
    } else {
        app.calendars
            .iter()
            .filter(|c| !app.options.hidden.contains(&c.id))
            .collect()
    };
    let keys: Vec<_> = visible.iter().map(|c| c.id.clone()).collect();
    let selected = keys
        .iter()
        .position(|id| filters.calendar.as_ref() == Some(id))
        .map_or(0, |i| i + 1);
    let title = if export {
        "All local calendars"
    } else {
        "All visible calendars"
    };
    ComboBox::new()
        .header("Calendar")
        .horizontal_alignment(H::Stretch)
        .selected_index(selected)
        .items_source(
            std::iter::once(title.to_string())
                .chain(visible.iter().map(|c| app.calendar_label(&c.id))),
        )
        .on_selection_changed(ctx.callback(move |i: Option<usize>| {
            Msg::Filter(Filter::Calendar(
                i.and_then(|n| n.checked_sub(1))
                    .and_then(|idx| keys.get(idx).cloned()),
            ))
        }))
}
fn dates(app: &Daymark, ctx: Ctx<'_>, f: &Filters) -> View {
    Grid::new()
        .columns([L::STAR, L::STAR])
        .column_spacing(12.)
        .children((
            dates::picker(ctx, "From", &f.start, app.reminder_zone, |v| {
                Msg::Filter(Filter::Start(v))
            }),
            dates::picker(ctx, "Through", &f.end, app.reminder_zone, |v| {
                Msg::Filter(Filter::End(v))
            })
            .grid_column(1),
        ))
        .into()
}
pub fn export(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let f = &app.export;
    let mut rows=vec![
        body("Save individual appointments from a local calendar or all local calendars, including hidden ones. Repeating series are expanded for these dates. Times, titles, locations and notes will be readable by anyone with the file.",p).into(),
        choices(app,ctx,f,true).into(),
        dates(app,ctx,f),
        body("Choose up to 1,096 days. Connected appointments, tasks and reminders are excluded. Save a Daymark backup to retain the full local calendar.",p).into()
    ];
    if let Err(err) = f.range() {
        rows.push(body(err, p).foreground(p.alert).into());
    }
    rows.push(
        row(
            10.,
            (
                available(
                    ctx,
                    "Export .ics…",
                    Msg::File(FileKind::SaveIcs),
                    p,
                    f.range().is_ok(),
                ),
                plain(ctx, "Reset", Msg::Filter(Filter::Reset)),
            ),
        )
        .into(),
    );
    panel(ctx, p, "Export appointments", Page::Backup, rows)
}
pub(super) fn search(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> Vec<View> {
    let f = &app.filters;
    let mut rows = vec![
        Grid::new()
            .columns([L::STAR, L::Star(1.7), L::Auto])
            .column_spacing(12.)
            .children((
                ComboBox::new()
                    .header("Search in")
                    .horizontal_alignment(H::Stretch)
                    .items_source(Part::ALL.map(Part::name))
                    .selected_index(Part::ALL.iter().position(|part| *part == f.field))
                    .on_selection_changed(
                        ctx.callback(|i: Option<usize>| Msg::Filter(Filter::Field(i.unwrap_or(0)))),
                    ),
                choices(app, ctx, f, false).grid_column(1),
                subtle(ctx, "Reset filters", Msg::Filter(Filter::Reset))
                    .grid_column(2)
                    .vertical_alignment(V::Bottom),
            ))
            .into(),
        check(ctx, "Limit to a date range", f.limited, |v| {
            Msg::Filter(Filter::Limited(v))
        })
        .into(),
    ];
    if f.limited {
        rows.push(dates(app, ctx, f));
    }
    let nearby = Query::nearby(app.date);
    let range = if f.limited {
        "Selected dates only.".to_string()
    } else {
        format!(
            "Repeating events from {} through {}.",
            nearby.first.format("%b %-d, %Y"),
            (nearby.first + Span::days(i64::from(nearby.days) - 1)).format("%b %-d, %Y")
        )
    };
    let count = if app.total_hits > 200 {
        format!("200 of {} results", app.total_hits)
    } else {
        format!(
            "{} result{}",
            app.total_hits,
            if app.total_hits == 1 { "" } else { "s" }
        )
    };
    rows.push(
        body(format!("{count}   ·   {range}"), p)
            .automation_live_setting(AutomationLiveSetting::Polite)
            .into(),
    );
    rows
}
