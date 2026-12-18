use super::*;

fn choice(
    ctx: Ctx<'_>,
    p: Palette,
    icon: &str,
    title: &str,
    description: &str,
    target: Page,
) -> View {
    Button::new()
        .style(ButtonStyle::Subtle)
        .padding(0.)
        .horizontal_content_alignment(H::Stretch)
        .horizontal_alignment(H::Stretch)
        .automation_name(title)
        .automation_help_text(description)
        .on_click(ctx.message(Msg::Start(target)))
        .content(
            Border::new()
                .border_brush(p.line)
                .border_thickness(1.)
                .corner_radius(10.)
                .padding(pad(18., 15.))
                .content(
                    Grid::new()
                        .columns([L::Auto, L::STAR, L::Auto])
                        .column_spacing(16.)
                        .children((
                            Border::new()
                                .width(42.)
                                .height(42.)
                                .corner_radius(21.)
                                .background(p.tint)
                                .content(glyph(icon, 18., p.main)),
                            column(4., (strong(title, 17., p.ink), body(description, p)))
                                .grid_column(1),
                            glyph("\u{e76c}", 14., p.subtle).grid_column(2),
                        )),
                ),
        )
        .into()
}
pub fn welcome(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let sample = app.profile.demo;
    let mark = Image::new()
        .source_svg(EncodedImage::new(
            include_bytes!("../../assets/horizon.svg").as_slice(),
        ))
        .width(64.)
        .height(64.);
    let items=vec![
        row(16.,(mark,label("Welcome to Daymark",36.,p.ink).font_family("Georgia")
            .automation_heading_level(AutomationHeadingLevel::Level1).vertical_alignment(V::Center))).into(),
        body("Start with one calendar or bring your schedules together. You can change any of these choices in Settings.",p).into(),
        choice(ctx,p,"\u{e77b}",if sample{"Explore sample accounts"}else{"Connect Google or Microsoft"},if sample{"Try offline examples from Google Calendar and Microsoft Outlook."}else{"Set up a desktop registration and sign in for read-only updates."},Page::Accounts),
        choice(ctx,p,"\u{e787}",if app.library.doc.events.is_empty(){"Start with a local calendar"}else{"Open my calendar"},"View your schedule and add an event. No account needed.",Page::Calendar),
        choice(ctx,p,"\u{e8b5}","Import from other apps",if sample{"Review a fictional import without scanning this PC."}else{"Review account suggestions, settings and calendars from this PC."},Page::Migration),
        choice(ctx,p,"\u{e8e5}","Bring a calendar file","Open an .ics file or restore a Daymark backup, including a Windows 0.15 backup.",Page::Backup),
        label("Daymark for Windows    ·    Preview 0.16",12.,p.subtle).into(),
    ];
    ScrollViewer::new()
        .content(column(16., items).max_width(660.).margin(pad(28., 32.)))
        .into()
}
pub fn recovery(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let mut items=vec![
        label("Recover your calendar",33.,p.ink).font_family("Georgia").automation_heading_level(AutomationHeadingLevel::Level1).into(),
        body(app.recovery.unwrap_or("Daymark couldn’t open the local calendar."),p).into(),
        body("Editing and automatic sync are paused. You can retry, review a saved calendar, or quit without changing the original. If you restore, Daymark first preserves any unreadable file in a recovery folder.",p).into(),
        label(app.profile.root.join("calendar.json").to_string_lossy(),14.,p.ink).text_wrapping(TextWrapping::Wrap).is_text_selection_enabled(true).into(),
        row(10.,(plain(ctx,"Retry",Msg::RetryFile),plain(ctx,"Choose a backup…",Msg::File(FileKind::ReadBackup)),subtle(ctx,"Quit",Msg::Quit))).into(),
        plain(ctx,"Recover calendar and tasks from a profile…",Msg::File(FileKind::ReadProfile)).into(),
        rule(p).into()
    ];
    if let Some(doc) = &app.available_backup {
        items.push(heading("Previous save available", p).into());
        items.push(
            body(
                format!(
                    "{} calendars   ·   {} event records   ·   {} tasks",
                    doc.calendars.len(),
                    doc.events.len(),
                    doc.tasks.len()
                ),
                p,
            )
            .into(),
        );
        items.push(action(ctx, "Review previous save", Msg::LastGood, p).into());
    } else {
        items.push(
            body(
                "No readable previous save was found. You can choose another Daymark JSON backup.",
                p,
            )
            .into(),
        );
    }
    ScrollViewer::new()
        .content(column(16., items).max_width(680.).margin(pad(30., 36.)))
        .into()
}
