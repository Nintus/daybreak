use super::*;
fn event_box(ctx: Ctx<'_>, title: &str, text: &str, key: Field) -> TextBox {
    field(ctx, title, text, move |s| Msg::Set(key, s))
}
fn editor_form(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let d = &app.draft;
    let e = &d.event;
    let mut items = vec![];
    let new = !app.library.doc.events.iter().any(|i| i.id == e.id) && e.series_id.is_none();
    let title = if e.series_id.is_some() {
        "Edit occurrence"
    } else if new {
        "New event"
    } else {
        "Edit event"
    };
    let back = if app.block.is_some() {
        Page::Tasks
    } else {
        Page::Calendar
    };
    let buttons = row(
        9.,
        (
            action(ctx, "Save event", Msg::SaveEvent, p),
            plain(ctx, "Check conflicts", Msg::Plan(Plan::CheckConflicts)),
            plain(ctx, "Cancel", Msg::Page(back)),
        ),
    );
    items.push(buttons.into());
    items.push(
        event_box(ctx, "Title", &e.title, Field::Title)
            .element_ref(&app.entry)
            .placeholder_text("What’s happening?")
            .into(),
    );
    let names = &app.library.doc.calendars;
    let ids: Vec<_> = names.iter().map(|c| c.id.clone()).collect();
    items.push(
        Grid::new()
            .columns([L::STAR, L::Auto])
            .column_spacing(16.)
            .children((
                ComboBox::new()
                    .automation_name("Calendar")
                    .items_source(names.iter().map(|c| c.name.clone()))
                    .selected_index(ids.iter().position(|id| *id == e.calendar_id))
                    .is_enabled(e.series_id.is_none())
                    .horizontal_alignment(H::Stretch)
                    .on_selection_changed(ctx.callback(move |i: Option<usize>| {
                        Msg::Set(
                            Field::Calendar,
                            ids.get(i.unwrap_or_default()).cloned().unwrap_or_default(),
                        )
                    })),
                check(ctx, "All day", e.all_day, |v| {
                    Msg::Set(Field::AllDay, v.to_string())
                })
                .grid_column(1),
            ))
            .into(),
    );
    items.push(
        check(ctx, "Show as free", e.show_as_free, |v| {
            Msg::Set(Field::Free, v.to_string())
        })
        .into(),
    );
    let mut dates = vec![
        dates::picker(ctx, "Start date", &d.start_day, app.reminder_zone, |s| {
            Msg::Set(Field::StartDay, s)
        })
        .into(),
        dates::picker(
            ctx,
            if e.all_day {
                "Last day, inclusive"
            } else {
                "End date"
            },
            &d.end_day,
            app.reminder_zone,
            |s| Msg::Set(Field::EndDay, s),
        )
        .grid_column(2)
        .into(),
    ];
    if !e.all_day {
        dates.push(
            event_box(ctx, "Start time", &d.start_at, Field::StartAt)
                .grid_column(1)
                .into(),
        );
        dates.push(
            event_box(ctx, "End time", &d.end_at, Field::EndAt)
                .grid_column(3)
                .into(),
        );
    }
    let time = if e.all_day {
        L::Pixel(0.)
    } else {
        L::Star(0.74)
    };
    items.push(
        Grid::new()
            .columns([L::STAR, time, L::STAR, time])
            .column_spacing(12.)
            .children(dates)
            .into(),
    );
    if !e.all_day {
        items.push(
            settings::zone_picker(ctx, "Event time zone", &d.zone, |s| {
                Msg::Set(Field::Zone, s)
            })
            .placeholder_text("Floating time")
            .into(),
        );
        items.push(body("Use a city such as America/Chicago. Leave the field blank to keep the same clock time when traveling.",p).into());
        for (name, day, time, late, field) in [
            (
                "Use the second start time",
                &d.start_day,
                &d.start_at,
                d.late_start,
                Field::LateStart,
            ),
            (
                "Use the second end time",
                &d.end_day,
                &d.end_at,
                d.late_end,
                Field::LateEnd,
            ),
        ] {
            if editor::ambiguous(day, time, &d.zone) {
                items.push(check(ctx, name, late, move |b| Msg::Set(field, b.to_string())).into());
            }
        }
    }
    items.push(
        event_box(ctx, "Location", &e.location, Field::Location)
            .placeholder_text("Place or meeting link")
            .into(),
    );
    let mut extras = vec![
        event_box(
            ctx,
            "Reminder in minutes before start",
            &d.reminder,
            Field::Reminder,
        )
        .placeholder_text("None")
        .grid_column(1)
        .into(),
    ];
    if e.series_id.is_none() && app.block.is_none() {
        extras.push(
            ComboBox::new()
                .header("Repeat")
                .horizontal_alignment(H::Stretch)
                .items_source(["Doesn’t repeat", "Daily", "Weekly", "Monthly", "Yearly"])
                .selected_index(
                    e.recurrence
                        .as_ref()
                        .map_or(0, |r| r.frequency as usize + 1),
                )
                .on_selection_changed(ctx.callback(|i: Option<usize>| {
                    Msg::Set(Field::Repeat, i.unwrap_or_default().to_string())
                }))
                .into(),
        );
    } else {
        extras.push(
            body(
                if e.series_id.is_some() {
                    "Only this occurrence will change."
                } else {
                    "This time block is linked to a task."
                },
                p,
            )
            .into(),
        );
    }
    items.push(
        Grid::new()
            .columns([L::STAR; 2])
            .column_spacing(12.)
            .children(extras)
            .into(),
    );
    if let Some(rule) = &e.recurrence {
        if rule.frequency == 1 {
            let mask = if rule.weekdays != 0 {
                rule.weekdays
            } else {
                1 << d
                    .start_day
                    .parse::<Date>()
                    .unwrap_or(app.date)
                    .weekday()
                    .num_days_from_sunday()
            };
            let mut buttons = vec![];
            for (idx, name) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                .iter()
                .enumerate()
            {
                let bit = 1 << ((idx + 1) % 7);
                let active = mask & bit != 0;
                let msg = Msg::Set(Field::Weekdays, (mask ^ bit).to_string());
                buttons.push(
                    if active {
                        action(ctx, name, msg, p)
                    } else {
                        plain(ctx, name, msg)
                    }
                    .into(),
                );
            }
            items.push(row(4., buttons).into());
        }
        if rule.frequency == 2 {
            items.push(
                ComboBox::new()
                    .header("Monthly pattern")
                    .items_source([
                        "Date of month",
                        "Same weekday position",
                        "Last matching weekday",
                    ])
                    .selected_index(rule.monthly_pattern as usize)
                    .on_selection_changed(ctx.callback(|i: Option<usize>| {
                        Msg::Set(Field::Pattern, i.unwrap_or_default().to_string())
                    }))
                    .into(),
            );
        }
        items.push(
            Grid::new()
                .columns([L::STAR; 3])
                .column_spacing(10.)
                .children((
                    event_box(ctx, "Interval", &d.interval, Field::Interval),
                    event_box(ctx, "Occurrence count", &d.count, Field::Count).grid_column(1),
                    dates::picker(ctx, "Or end date", &d.until, app.reminder_zone, |s| {
                        Msg::Set(Field::Until, s)
                    })
                    .grid_column(2),
                ))
                .into(),
        );
        items.push(
            row(
                10.,
                (
                    body("Leave count and end date blank to repeat indefinitely.", p)
                        .vertical_alignment(V::Center),
                    subtle(ctx, "Clear end date", Msg::Set(Field::Until, String::new()))
                        .is_enabled(!d.until.is_empty()),
                ),
            )
            .into(),
        );
    }
    items.push(
        event_box(ctx, "Notes", &e.notes, Field::Notes)
            .accepts_return(true)
            .text_wrapping(TextWrapping::Wrap)
            .min_height(86.)
            .into(),
    );
    items.push(action(ctx, "Save event", Msg::SaveEvent, p).into());
    panel(ctx, p, title, back, items)
}

fn detail(app: &Daymark, ctx: Ctx<'_>, p: Palette, e: &Event) -> View {
    let local = model::project(e, app.display);
    let mut items = vec![];
    items.push(
        strong(&e.title, 24., p.ink)
            .text_wrapping(TextWrapping::Wrap)
            .into(),
    );
    let date = local.start.format("%A, %B %-d, %Y").to_string();
    let when = if local.all_day {
        let last = local.end.date() - Span::days(1);
        if last == local.start.date() {
            format!("{date}   ·   All day")
        } else {
            format!("{date} through {}   ·   All day", last.format("%B %-d, %Y"))
        }
    } else {
        let last = if local.start.date() == local.end.date() {
            String::new()
        } else {
            local.end.format("%b %-d, ").to_string()
        };
        let suffix = match (e.start_utc, e.end_utc) {
            (Some(a), Some(b)) => {
                let from = a.with_timezone(&app.display);
                let to = b.with_timezone(&app.display);
                if from.offset() == to.offset() {
                    format!("{}   (UTC{})", app.display.name(), from.format("%:z"))
                } else {
                    format!(
                        "{}   UTC{} → UTC{}",
                        app.display.name(),
                        from.format("%:z"),
                        to.format("%:z")
                    )
                }
            }
            _ => "Floating time".into(),
        };
        if e.is_marker() {
            format!(
                "{date}\n{}   ·   {suffix}   ·   No duration",
                app.clock(local.start.time())
            )
        } else {
            format!(
                "{date}\n{} – {last}{}   ·   {suffix}",
                app.clock(local.start.time()),
                app.clock(local.end.time())
            )
        }
    };
    items.push(body(when, p).into());
    if let (Some(other), Some(start), Some(end)) = (app.secondary(), e.start_utc, e.end_utc) {
        let (a, b) = (start.with_timezone(&other), end.with_timezone(&other));
        let last = if a.date_naive() == b.date_naive() {
            String::new()
        } else {
            b.format("%a, %b %-d  ").to_string()
        };
        items.push(
            body(
                format!(
                    "{}   ·   {}  {} – {last}{}",
                    other.name(),
                    a.format("%a, %b %-d"),
                    app.clock(a.time()),
                    app.clock(b.time())
                ),
                p,
            )
            .into(),
        );
    }
    items.push(
        row(
            9.,
            (
                dot(app.color(&e.calendar_id)),
                strong(app.calendar_label(&e.calendar_id), 15., p.ink),
            ),
        )
        .into(),
    );
    if let Some(links) = app.accounts.iter().find_map(|a| a.links.get(&e.id)) {
        use daymark_calendar::sync::Destination::*;
        let mut buttons = vec![];
        for kind in [Meet, Teams, Calendar, Outlook] {
            if links.url(kind).is_some() {
                let title = format!("{}   ↗", kind.title());
                let command = Msg::Meeting(e.id, kind);
                let button = if matches!(kind, Meet | Teams) && !app.profile.demo {
                    action(ctx, &title, command, p)
                } else {
                    plain(ctx, &title, command)
                };
                buttons.push(button.is_enabled(!app.profile.demo).into());
            }
        }
        items.push(row(8., buttons).into());
        if app.profile.demo {
            items.push(body("Sample meeting links are shown for preview only.", p).into());
        }
    }
    if !e.location.is_empty() {
        items.push(body(&e.location, p).is_text_selection_enabled(true).into());
    }
    if !e.notes.is_empty() {
        items.push(
            label(&e.notes, 14., p.ink)
                .text_wrapping(TextWrapping::Wrap)
                .is_text_selection_enabled(true)
                .into(),
        );
    }
    if e.show_as_free {
        items.push(body("Available   ·   Does not block time", p).into());
    }
    if let Some(n) = e.reminder_minutes {
        let enabled = app.options.reminders
            && (!e.calendar_id.starts_with("remote-")
                || app.options.reminder_calendars.contains(&e.calendar_id));
        let when = if n == 0 {
            "At start".into()
        } else {
            format!("{n} minutes before")
        };
        let off = if enabled {
            ""
        } else {
            "   ·   Off on this PC"
        };
        items.push(body(format!("Reminder   ·   {when}{off}"), p).into());
    }
    items.push(
        plain(
            ctx,
            "Show on calendar",
            Msg::Select(local.start.date(), true),
        )
        .into(),
    );
    if !e.calendar_id.starts_with("remote-") {
        items.push(plain(ctx, "Duplicate…", Msg::Plan(Plan::Duplicate)).into());
    }
    if !e.calendar_id.starts_with("remote-") {
        items.push(plain(ctx, "Move…", Msg::Move).tooltip("Move this appointment (Ctrl+M)"));
    }
    if e.calendar_id.starts_with("remote-") {
        items.push(body("This is a read-only download. Change it in Google or Outlook, then sync to see the update.",p).into());
        items.push(plain(ctx, "Calendar accounts", Msg::Page(Page::Accounts)).into());
    } else if e.series_id.is_some() {
        items.push(
            row(
                10.,
                (
                    action(ctx, "Edit this event", Msg::Edit(false), p),
                    plain(ctx, "Edit series", Msg::Edit(true)),
                ),
            )
            .into(),
        );
        items.push(
            row(
                10.,
                (
                    subtle(ctx, "Skip occurrence…", Msg::Ask(Confirm::Delete(false))),
                    subtle(ctx, "Delete series…", Msg::Ask(Confirm::Delete(true))),
                ),
            )
            .into(),
        );
    } else {
        items.push(
            row(
                10.,
                (
                    action(ctx, "Edit event", Msg::Edit(false), p),
                    plain(ctx, "Delete…", Msg::Ask(Confirm::Delete(false))),
                ),
            )
            .into(),
        );
    }
    panel(
        ctx,
        p,
        "Event details",
        if app.query.is_empty() {
            Page::Calendar
        } else {
            Page::Search
        },
        items,
    )
}

fn task_editor(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let mut rows=vec![
        field(ctx,"Task",&app.task.title,Msg::TaskTitle).element_ref(&app.entry).into(),
        Grid::new().columns([L::STAR,L::Auto]).column_spacing(10.).children((
            dates::picker(ctx,"Due date",&app.task_date,app.reminder_zone,Msg::TaskDate),
            plain(ctx,"Clear date",Msg::TaskDate(String::new())).grid_column(1).vertical_alignment(V::Bottom)
        )).into(),
        planning::task_fields(app,ctx),
        body("Set a list name to create one, or leave it blank for Inbox. The estimate sets the length of new time blocks.",p).into(),
        field(ctx,"Notes",&app.task.notes,Msg::TaskNotes).accepts_return(true).text_wrapping(TextWrapping::Wrap).min_height(84.).into(),
        check(ctx,"Important",app.task.is_important,Msg::TaskImportant).into(),
        action(ctx,"Save task",Msg::SaveTask,p).into()
    ];
    if app.library.doc.tasks.iter().any(|t| t.id == app.task.id) {
        rows.push(
            subtle(
                ctx,
                "Delete task…",
                Msg::Ask(Confirm::DeleteTask(app.task.id)),
            )
            .into(),
        );
    }
    panel(ctx, p, "Task", Page::Tasks, rows)
}
fn confirm(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let Some(confirm) = &app.confirm else {
        return Border::new().into();
    };
    let (title,details,ok)=match confirm{
        Confirm::Registration(provider,_)=>("Replace desktop registration?",format!("Save new {} application details on this PC. Your downloaded calendars and selections stay available. Accounts using a different client ID will need to reconnect with the same sign-in before updating. No online calendars will change.",provider.name()),"Save registration"),
        Confirm::Profile(archive)=>("Restore local profile?",archive.review(app),"Restore profile"),
        Confirm::Recover(doc)=>("Recover from this save?",format!("Use {} calendars, {} event records and {} tasks. Any unreadable original will first be copied to the recovery folder. Connected calendars are unchanged.",doc.calendars.len(),doc.events.len(),doc.tasks.len()),"Recover calendar"),
        Confirm::ApplyImport(review)=>("Review your import",review.details(),"Import selected"),
        Confirm::ForgetLogin(person)=>("Remove sign-in suggestion?",format!("Forget {} on this PC. Your online account and calendars will stay unchanged.",person.login),"Remove"),
        Confirm::Delete(true)=>("Delete the series?","All occurrences and individual changes will be removed. You can undo this during this session.".into(),"Delete series"),
        Confirm::Delete(false)=>("Remove this appointment?","Only this appointment will be removed. You can undo this during this session.".into(),"Remove"),
        Confirm::Reset=>("Reset individual changes?","Changing the schedule will clear moved and skipped occurrences. Save the new series schedule?".into(),"Reset and save"),
        Confirm::DeleteSet(_)=>("Remove this set?","Calendars and events stay on this PC.".into(),"Remove set"),
        Confirm::DeleteCalendar(_)=>("Remove this calendar?","Only empty local calendars can be removed.".into(),"Remove calendar"),
        Confirm::DeleteTask(_)=>("Remove this task?","An existing calendar time block will stay in place.".into(),"Remove task"),
        Confirm::Disconnect(id)=>("Disconnect this account?",format!("Remove the saved download and sign-in for {} from this Windows profile. Events on the provider stay unchanged. To revoke app access, use the provider’s account settings.",app.account(*id).map_or("this account",|a|a.label.as_str())),"Disconnect"),
        Confirm::ForgetApp(provider)=>("Remove registration?",format!("Remove the saved {} application details from this PC. Your online registration stays in place.",provider.name()),"Remove"),
        Confirm::Restore(doc)=>("Restore local calendar?",format!("Replace local data with {} calendars, {} appointments and {} tasks. Connected accounts stay separate. The current calendar will be backed up before the change.",doc.calendars.len(),doc.events.len(),doc.tasks.len()),"Restore"),
        Confirm::Import(_,n)=>("Add imported events?",format!("Add {n} new appointments to {}. Imported records are local copies. No calendar invitations will be sent.",app.calendar_name(&app.default_calendar())),"Import")
    };
    panel(
        ctx,
        p,
        title,
        app.previous,
        vec![
            body(details, p).into(),
            row(
                10.,
                (plain(ctx, "Cancel", Msg::No), action(ctx, ok, Msg::Yes, p)),
            )
            .into(),
        ],
    )
}
pub fn page(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    match app.page{
        Page::Details=>app.current.as_ref().map(|e|detail(app,ctx,p,e)).unwrap_or_else(||Border::new().into()),
        Page::Confirm=>confirm(app,ctx,p),
        Page::Edit=>editor_form(app,ctx,p),
        Page::Move=>{
            let Some(item)=&app.current else{return Border::new().into()};
            let mut content=vec![heading(&item.title,p).into()];
            if item.all_day{
                content.push(body("Choose a new first day. The number of days stays the same.",p).into());
                content.push(dates::picker(ctx,"Date",&app.move_date,app.reminder_zone,Msg::MoveDate).into());
                content.push(row(8.,(plain(ctx,"−1 day",Msg::Offset(-1440)),plain(ctx,"+1 day",Msg::Offset(1440)),
                    plain(ctx,"+1 week",Msg::Offset(10080)))).into());
            }else{
                content.push(body(format!("Choose a new start in {}. The duration stays the same. Only this appointment will move.",app.display.name()),p).into());
                content.push(Grid::new().columns([L::STAR,L::STAR]).column_spacing(12.).children((
                    dates::picker(ctx,"Date",&app.move_date,app.reminder_zone,Msg::MoveDate),
                    field(ctx,"Time",&app.move_clock,Msg::MoveClock).element_ref(&app.entry).grid_column(1)
                )).into());
                content.push(row(8.,(plain(ctx,"−1 day",Msg::Offset(-1440)),plain(ctx,"−15 min",Msg::Offset(-15)),
                    plain(ctx,"+15 min",Msg::Offset(15)),plain(ctx,"+1 day",Msg::Offset(1440)))).into());
            }
            if item.start_utc.is_some()&&editor::ambiguous(&app.move_date,&app.move_clock,app.display.name()){
                content.push(check(ctx,"Use the second occurrence of this time",app.move_late,Msg::MoveLate).into());
            }
            content.push(row(9.,(action(ctx,"Move event",Msg::ApplyMove,p),plain(ctx,"Cancel",Msg::Page(Page::Details)))).into());
            panel(ctx,p,"Move event",Page::Details,content)
        }
        Page::TaskEdit=>task_editor(app,ctx,p),
        Page::Jump=>panel(ctx,p,"Go to date",Page::Calendar,vec![
            Grid::new().columns([L::STAR,L::STAR,L::Auto]).column_spacing(12.).children((
                field(ctx,"Date (YYYY-MM-DD)",&app.jump,Msg::Jump).element_ref(&app.entry),
                dates::picker(ctx,"Calendar",&app.jump,app.reminder_zone,Msg::Jump).grid_column(1),
                action(ctx,"Go",Msg::Go,p).grid_column(2).vertical_alignment(V::Bottom)
            )).into(),
            row(8.,(plain(ctx,"Today",Msg::Today),plain(ctx,"Tomorrow",Msg::Select(app.now.date_naive()+Span::days(1),false)),
                plain(ctx,"Next week",Msg::Select(app.date+Span::days(7),false)))).into(),
        ]),
        Page::Quick=>panel(ctx,p,"Quick Add",Page::Calendar,vec![
            field(ctx,"Describe an appointment",&app.quick,Msg::Quick).element_ref(&app.entry).placeholder_text("Lunch tomorrow at noon for 45m").into(),
            body("Try “Yoga Friday at 8am every week remind 10m before” or “Vacation 2027-06-12 all day”. Review the details before saving.",p).into(),
            action(ctx,"Review event",Msg::ParseQuick,p).into()
        ]),
        Page::Reminders=>{
            let mut rows=vec![
                flag(ctx,"Enable reminders on this PC",app.options.reminders,Msg::Reminder).into(),
                body("Daymark checks reminders while it runs. All-day alerts count back from 9 AM in the device time zone. Snoozes and dismissals stay on this PC.",p).into()
            ];
            if app.due.is_empty(){rows.push(heading("You’re all caught up",p).into());}
            for (key,e) in &app.due{
                let local=model::project(e,app.display);
                rows.push(heading(&e.title,p).into());
                rows.push(body(format!("{}   ·   {}   ·   {}",local.start.format("%b %-d"),if local.all_day{"All day".into()}else{app.clock(local.start.time())},app.calendar_label(&e.calendar_id)),p).into());
                rows.push(row(8.,(plain(ctx,"Snooze 5 min",Msg::Dismiss(key.clone(),5)),plain(ctx,"Snooze 10 min",Msg::Dismiss(key.clone(),10)),plain(ctx,"Dismiss",Msg::Dismiss(key.clone(),0)))).into());
            }
            if !app.owners.is_empty(){
                rows.push(rule(p).into());
                rows.push(heading("Connected calendars",p).into());
                rows.push(body("Choose which calendars can alert you here, even when hidden. Your phone or other calendar apps may alert you separately. Daymark uses the last download, including while offline.",p).into());
                rows.push(body("Daymark uses the Google popup closest to the event or the Outlook reminder, up to a week in advance. Email alerts stay with the provider.",p).into());
                for c in app.calendars.iter().filter(|c|app.owners.contains_key(&c.id)){
                    let id=c.id.clone();
                    rows.push(check(ctx,&app.calendar_label(&id),app.options.reminder_calendars.contains(&id),
                        move |on|Msg::CalendarReminder(id.clone(),on)).is_enabled(app.options.reminders).into());
                }
            }
            panel(ctx,p,"Reminders",Page::Calendar,rows)
        }
        _=>unreachable!(),
    }
}
