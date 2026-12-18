//! WinUI 3 controls only. The Paper layout keeps the schedule and account
//! controls separate from the main calendar and switches to a single pane at
//! narrow widths. All saved times come from the shared calendar crate.
use crate::{
    accounts,
    app::{CloseMode, Confirm, Daymark, Geometry, Message as Msg, Mode, Page, Prompt},
    editor::{self, Field},
    platform::FileKind,
    theme::{self, Palette, Theme, blend, readable, rgb},
};
use GridLength as L;
use HorizontalAlignment as H;
use VerticalAlignment as V;
use chrono::{Datelike, Duration as Span, NaiveDate as Date, NaiveTime, Timelike, Utc};
use daymark_calendar::{
    model::{self, Event, Task},
    sync::{Problem, Provider},
};
use std::rc::Rc;
use windows_reactor::*;
mod calendar;
mod dates;
mod filters;
mod planning;
use crate::app::planning::Request as Plan;
mod connections;
mod forms;
mod migration;
mod settings;
mod start;

type Ctx<'a> = &'a ViewContext<Daymark>;
fn pad(x: f64, y: f64) -> Thickness {
    Thickness::new(x, y, x, y)
}
fn label(text: impl AsRef<str>, size: f64, color: Color) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_size(size)
        .foreground(color)
        .text_trimming(TextTrimming::CharacterEllipsis)
}
fn strong(text: impl AsRef<str>, size: f64, color: Color) -> TextBlock {
    label(text, size, color).font_weight(FontWeight::SEMI_BOLD)
}
fn body(text: impl AsRef<str>, p: Palette) -> TextBlock {
    label(text, 14., p.subtle).text_wrapping(TextWrapping::Wrap)
}
fn heading(text: impl AsRef<str>, p: Palette) -> TextBlock {
    strong(text, 18., p.ink)
        .margin(Thickness::new(0., 10., 0., 0.))
        .automation_heading_level(AutomationHeadingLevel::Level2)
}
fn row(space: f64, children: impl IntoViews) -> StackPanel {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(space)
        .vertical_alignment(V::Center)
        .children(children)
}
fn column(space: f64, children: impl IntoViews) -> StackPanel {
    StackPanel::new().spacing(space).children(children)
}
fn plain(ctx: Ctx<'_>, title: &str, msg: Msg) -> Button {
    Button::new()
        .automation_name(title)
        .content(title)
        .on_click(ctx.message(msg))
}
fn subtle(ctx: Ctx<'_>, title: &str, msg: Msg) -> Button {
    plain(ctx, title, msg).style(ButtonStyle::Subtle)
}
fn action(ctx: Ctx<'_>, title: &str, msg: Msg, p: Palette) -> Button {
    Button::new()
        .style(ButtonStyle::Subtle)
        .padding(0.)
        .content(
            Border::new()
                .background(p.main)
                .corner_radius(5.)
                .padding(pad(17., 7.))
                .content(strong(title, 14., p.on_main)),
        )
        .automation_name(title)
        .on_click(ctx.message(msg))
}
fn available(ctx: Ctx<'_>, title: &str, msg: Msg, p: Palette, enabled: bool) -> Button {
    if enabled {
        action(ctx, title, msg, p)
    } else {
        plain(ctx, title, msg).is_enabled(false)
    }
}
fn glyph(text: &str, size: f64, c: Color) -> FontIcon {
    FontIcon::new().glyph(text).font_size(size).foreground(c)
}
fn symbol(ctx: Ctx<'_>, title: &str, text: &str, msg: Msg, p: Palette) -> Button {
    Button::new()
        .style(ButtonStyle::Subtle)
        .width(36.)
        .height(35.)
        .padding(0.)
        .automation_name(title)
        .automation_help_text(title)
        .content(glyph(text, 16., p.ink))
        .on_click(ctx.message(msg))
}
fn dot(color: Color) -> Border {
    Border::new()
        .width(10.)
        .height(10.)
        .background(color)
        .corner_radius(5.)
        .vertical_alignment(V::Center)
}
fn rule(p: Palette) -> Border {
    Border::new().height(1.).background(p.line)
}
fn field(
    ctx: Ctx<'_>,
    title: &str,
    value: &str,
    callback: impl Fn(String) -> Msg + 'static,
) -> TextBox {
    TextBox::new()
        .automation_name(title)
        .header(title)
        .text(value)
        .on_text_changed(ctx.callback(move |s: Rc<str>| callback(s.to_string())))
}
fn input(
    ctx: Ctx<'_>,
    title: &str,
    value: &str,
    callback: impl Fn(String) -> Msg + 'static,
) -> TextBox {
    TextBox::new()
        .automation_name(title)
        .placeholder_text(title)
        .text(value)
        .on_text_changed(ctx.callback(move |s: Rc<str>| callback(s.to_string())))
}
fn check(
    ctx: Ctx<'_>,
    name: &str,
    value: bool,
    callback: impl Fn(bool) -> Msg + 'static,
) -> CheckBox {
    CheckBox::new()
        .is_checked(value)
        .automation_name(name)
        .content(name)
        .on_is_checked_changed(ctx.callback(move |v: Option<bool>| callback(v.unwrap_or(false))))
}
fn flag(
    ctx: Ctx<'_>,
    name: &str,
    value: bool,
    callback: impl Fn(bool) -> Msg + 'static,
) -> ToggleSwitch {
    ToggleSwitch::new()
        .is_on(value)
        .automation_name(name)
        .header(name)
        .on_toggled(ctx.callback(callback))
}
// Native item containers are materialized on demand. Keys identify a
// position, with new content and handlers bound to each slot on every update.
// This keeps index keys stable across paging without retaining stale hits.
fn repeated<T: 'static>(rows: Vec<T>, render: impl Fn(&T) -> View + 'static) -> ItemsRepeater {
    ItemsRepeater::new().virtual_source(VirtualSource::new(0, rows.len(), Key::from, move |i| {
        render(&rows[i])
    }))
}
fn panel(ctx: Ctx<'_>, p: Palette, name: &str, back: Page, content: Vec<View>) -> View {
    let title = row(
        10.,
        (
            symbol(ctx, "Back", "\u{e72b}", Msg::Page(back), p),
            strong(name, 26., p.ink)
                .automation_heading_level(AutomationHeadingLevel::Level1)
                .vertical_alignment(V::Center),
        ),
    );
    let payload = column(14., content).margin(Thickness::new(2., 12., 16., 36.));
    Grid::new()
        .rows([L::Auto, L::STAR])
        .max_width(825.)
        .margin(Thickness::new(32., 14., 26., 0.))
        .children((
            title,
            ScrollViewer::new()
                .grid_row(1)
                .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
                .content(payload),
        ))
        .into()
}

fn notice(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    if app.notice.is_empty() {
        return Border::new().height(0.).into();
    }
    let color = if app.failed { p.alert } else { p.main };
    Grid::new()
        .columns([L::STAR, L::Auto])
        .background(blend(p.paper, color, 0.09))
        .children((
            label(&app.notice, 14., color)
                .margin(pad(18., 9.))
                .text_wrapping(TextWrapping::Wrap)
                .automation_live_setting(AutomationLiveSetting::Polite),
            symbol(ctx, "Dismiss message", "\u{e711}", Msg::ResetNotice, p).grid_column(1),
        ))
        .into()
}

fn left_width(app: &Daymark) -> f64 {
    if app.page == Page::Welcome
        || app.recovery.is_some()
        || app.options.collapsed
        || app.size.width < 980.
    {
        0.
    } else {
        (app.size.width * 0.225).clamp(236., 322.)
    }
}
fn main_width(app: &Daymark) -> f64 {
    app.size.width - left_width(app)
}
fn keyboard(ctx: Ctx<'_>, app: &Daymark) -> RoutedCallback<KeyEventInfo> {
    let sender = ctx.sender();
    let day = app.date;
    let plan_back = app.plan.back.unwrap_or(Page::Calendar);
    let task_block = app.block.is_some();
    let page = app.page;
    let dialog = app.prompt.is_some();
    let drawer = app.drawer;
    RoutedCallback::new(move |key: KeyEventInfo| {
        if dialog {
            return false;
        }
        let ctrl = key.modifiers.contains(InputModifiers::CONTROL);
        let shift = key.modifiers.contains(InputModifiers::SHIFT);
        let cmd = match (key.key.0, ctrl, page) {
            (27, false, _) if drawer => Msg::CloseSidebar,
            (27, false, Page::Plan) => Msg::Page(plan_back),
            (27, false, Page::Edit) if task_block => Msg::Page(Page::Tasks),
            (27, false, Page::TaskEdit) => Msg::Page(Page::Tasks),
            (27, false, Page::Export) => Msg::Page(Page::Backup),
            (27, false, Page::Move) => Msg::Page(Page::Details),
            (27, false, Page::Confirm) => Msg::No,
            (27, false, Page::Choose(_) | Page::Setup(_) | Page::Migration | Page::Diagnostics) => {
                Msg::Page(Page::Accounts)
            }
            (27, false, _) => Msg::Page(Page::Calendar),
            (13, false, Page::Move) => Msg::ApplyMove,
            (77, true, Page::Details) => Msg::Move,
            (78, true, Page::Calendar) if shift => Msg::Page(Page::Quick),
            (80, true, Page::Calendar) => Msg::Plan(Plan::Find(None)),
            (78, true, Page::Tasks) => Msg::NewTask,
            (84, true, Page::Calendar) if shift => Msg::Page(Page::Tasks),
            (13, false, Page::Quick) => Msg::ParseQuick,
            (13, false, Page::Jump) => Msg::Go,
            (83, true, Page::Edit) => Msg::SaveEvent,
            (83, true, Page::TaskEdit) => Msg::SaveTask,
            (70, true, Page::Calendar | Page::Search) => Msg::FocusSearch,
            (78, true, Page::Calendar) => Msg::New(day, 540),
            (71, true, Page::Calendar) => Msg::Page(Page::Jump),
            (81, true, Page::Calendar) => Msg::Page(Page::Quick),
            (82, true, Page::Calendar | Page::Accounts) => Msg::RefreshAll,
            (90, true, Page::Calendar) => Msg::Undo(shift),
            (89, true, Page::Calendar) => Msg::Undo(true),
            (49, true, Page::Calendar) => Msg::Mode(Mode::Day),
            (50, true, Page::Calendar) => Msg::Mode(Mode::Week),
            (51, true, Page::Calendar) => Msg::Mode(Mode::Month),
            (52, true, Page::Calendar) => Msg::Mode(Mode::Agenda),
            (53, true, Page::Calendar) => Msg::Mode(Mode::WorkWeek),
            (54, true, Page::Calendar) => Msg::Mode(Mode::Multi),
            (55, true, Page::Calendar) => Msg::Mode(Mode::Year),
            (37, true, Page::Calendar) => Msg::Step(-1),
            (39, true, Page::Calendar) => Msg::Step(1),
            (84, true, Page::Calendar) => Msg::Today,
            _ => return false,
        };
        sender.send(cmd)
    })
}
fn brand(ctx: Ctx<'_>, app: &Daymark, p: Palette) -> View {
    let mark = Image::new()
        .source_svg(EncodedImage::new(
            include_bytes!("../assets/horizon.svg").as_slice(),
        ))
        .width(30.)
        .height(30.);
    let mut title = TitleBar::new()
        .preferred_height(WindowTitleBarHeight::Tall)
        .left_header(
            row(
                10.,
                (
                    mark,
                    strong("Daymark", 22., p.ink).vertical_alignment(V::Center),
                ),
            )
            .margin(Thickness::new(
                if app.page == Page::Welcome || app.recovery.is_some() {
                    14.
                } else {
                    0.
                },
                0.,
                8.,
                0.,
            )),
        )
        .is_pane_toggle_button_visible(app.page != Page::Welcome && app.recovery.is_none())
        .on_pane_toggle_requested(ctx.message(Msg::ToggleSidebar));
    if app.profile.demo {
        title = title.subtitle("Sample");
    }
    if matches!(app.page, Page::Calendar | Page::Search) {
        let search = input(ctx, "Search calendar", &app.query, Msg::Search)
            .element_ref(&app.search)
            .width((app.size.width * 0.27).clamp(180., 435.));
        title = title.content(search);
    }
    if !app.due.is_empty() && !app.editing() {
        title = title.right_header(action(
            ctx,
            &format!("{} due", app.due.len()),
            Msg::Page(Page::Reminders),
            p,
        ));
    }
    title.into()
}

pub fn render(app: &Daymark, ctx: &mut ViewContext<Daymark>) -> View {
    let p = app.palette();
    ctx.window_title(crate::tray::title(app.profile.demo));
    ctx.on_window_size(ctx.callback(Msg::Resize));
    ctx.on_window_placement(ctx.callback(Msg::Place));
    if matches!(
        app.page,
        Page::Edit | Page::TaskEdit | Page::Quick | Page::Jump | Page::Move
    ) {
        let entry = app.entry.clone();
        ctx.use_effect("focus-editor", app.page, move || {
            let _ = entry.request_focus();
            None
        });
    }
    ctx.on_color_scheme(ctx.callback(Msg::Scheme));
    let visuals = WindowVisuals::new()
        .initial_placement(app.initial)
        .constraints(WindowConstraints {
            min_width: Some(740.),
            min_height: Some(500.),
            ..Default::default()
        })
        .theme(app.options.theme.window(p));
    ctx.window_visuals(visuals);
    let area = match app.page {
        Page::Welcome => start::welcome(app, ctx, p),
        Page::Recovery => start::recovery(app, ctx, p),
        Page::Tasks => planning::tasks(app, ctx, p),
        Page::Plan => planning::finder(app, ctx, p),
        Page::Export => filters::export(app, ctx, p),
        Page::Calendar => calendar::page(app, ctx, p),
        Page::Search => calendar::results(app, ctx, p),
        Page::Accounts | Page::Diagnostics | Page::Setup(_) | Page::Choose(_) => {
            connections::page(app, ctx, p)
        }
        Page::Migration => migration::page(app, ctx, p),
        Page::Settings | Page::Backup | Page::Calendars => settings::page(app, ctx, p),
        _ => forms::page(app, ctx, p),
    };
    let left = left_width(app);
    let mut parts = vec![
        Border::new()
            .grid_column(1)
            .transitions_optional((!app.options.reduced).then_some([ThemeTransition::Content]))
            .content(area)
            .into(),
    ];
    if left > 0. {
        parts.push(calendar::sidebar(app, ctx, p, left));
    }
    if app.drawer {
        let scrim = Button::new()
            .style(ButtonStyle::Subtle)
            .automation_name("Close schedule")
            .background(Color::argb(50, 0, 0, 0))
            .horizontal_alignment(H::Stretch)
            .vertical_alignment(V::Stretch)
            .grid_column(1)
            .on_click(ctx.message(Msg::CloseSidebar));
        let drawer = Grid::new()
            .columns([L::Pixel(306.), L::STAR])
            .grid_column(1)
            .children((calendar::sidebar(app, ctx, p, 306.), scrim));
        parts.push(drawer.into());
    }
    let root = Grid::new()
        .columns([L::Pixel(left), L::STAR])
        .children(parts)
        .grid_row(2);
    Border::new()
        .background(p.paper)
        .on_preview_key_down(keyboard(ctx, app))
        .content(Grid::new().rows([L::Auto, L::Auto, L::STAR]).children((
            brand(ctx, app, p),
            Border::new().grid_row(1).content(notice(app, ctx, p)),
            root,
        )))
        .content_dialog(close_dialog(app, ctx))
}

fn close_dialog(app: &Daymark, ctx: Ctx<'_>) -> ContentDialog {
    let dialog = ContentDialog::new()
        .is_open(app.prompt.is_some())
        .close_button_text("Cancel")
        .on_closed(ctx.callback(Msg::Answer));
    match app.prompt{
        Some(Prompt::Leave)=>dialog.title("Discard your changes?")
            .content("This draft hasn’t been saved. Stay here to finish editing or discard it to continue.")
            .primary_button_text("Discard changes").close_button_text("Keep editing"),
        Some(Prompt::Unsaved{..})=>dialog.title("Quit with unsaved changes?")
            .content("Your draft will be lost. Cancel to finish editing.")
            .primary_button_text("Discard and quit"),
        _=>dialog.title("When you close Daymark")
            .content("Keep Daymark in the system tray to sync calendars and check reminders. Quit to stop both and free memory. You can change this later in Settings.")
            .primary_button_text("Keep in tray")
            .secondary_button_text("Quit Daymark"),
    }
}
