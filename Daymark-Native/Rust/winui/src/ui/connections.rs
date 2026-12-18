use super::*;
use crate::accounts::SetupStatus;
use daymark_calendar::oauth::Registration;

fn progress(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> Vec<View> {
    let Some(job) = &app.job else { return vec![] };
    vec![
        Grid::new()
            .columns([L::Auto, L::STAR, L::Auto])
            .column_spacing(12.)
            .children((
                ProgressRing::new().is_active(true).height(24.).width(24.),
                body(&job.text, p)
                    .grid_column(1)
                    .vertical_alignment(V::Center)
                    .automation_live_setting(AutomationLiveSetting::Polite),
                plain(ctx, "Cancel", Msg::Cancel).grid_column(2),
            ))
            .into(),
    ]
}
fn provider_card(provider: Provider, app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let status = app.registrations.get(provider);
    let ready = status.ready();
    let (name, summary) = match provider {
        Provider::Google => ("Google Calendar", "Gmail and Google Workspace"),
        Provider::Microsoft => ("Microsoft Outlook", "Outlook.com and Microsoft 365"),
    };
    let summary = if app.profile.demo {
        summary.to_string()
    } else {
        format!("{summary}\n{}", status.label())
    };
    let setup = match status {
        SetupStatus::Missing => "Set up",
        SetupStatus::Ready => "Setup",
        SetupStatus::Unreadable => "Repair",
    };
    let mut commands = vec![plain(ctx, setup, Msg::Page(Page::Setup(provider))).into()];
    if app.profile.demo {
        let existing = app.accounts.iter().any(|a| a.provider == provider);
        if !existing {
            commands.push(
                available(
                    ctx,
                    &format!("Try {} sample", provider.name()),
                    Msg::Connect(provider),
                    p,
                    app.job.is_none(),
                )
                .into(),
            );
        }
    } else if ready {
        commands.push(
            available(
                ctx,
                "Connect",
                Msg::Connect(provider),
                p,
                app.job.is_none() && !app.profile.demo,
            )
            .into(),
        );
    }
    Border::new()
        .background(p.margin)
        .corner_radius(9.)
        .padding(pad(20., 19.))
        .content(
            Grid::new()
                .columns([L::STAR, L::Auto])
                .column_spacing(8.)
                .children((
                    column(3., (strong(name, 17., p.ink), body(summary, p))),
                    row(8., commands).grid_column(1),
                )),
        )
        .into()
}
fn setup(app: &Daymark, ctx: Ctx<'_>, p: Palette, provider: Provider) -> View {
    let google = provider == Provider::Google;
    let status = app.registrations.get(provider);
    let ready = status.ready();
    let connected = app.accounts.iter().any(|a| a.provider == provider);
    let can_change = !app.profile.demo && app.job.is_none();
    let mut items = progress(app, ctx, p);
    if app.profile.demo {
        items.push(body("These instructions are available in the sample. Open Daymark normally to connect a real account.",p).into());
    }
    items.push(body("This preview uses your own desktop application registration. Register once, then sign in with your browser. Keep all client files on your PC.",p).into());
    if status == SetupStatus::Unreadable {
        items.push(label("Daymark couldn’t open a valid registration for this provider. Save the desktop registration again. Your downloaded calendars will stay on this PC.",14.,p.alert).text_wrapping(TextWrapping::Wrap).into());
    }
    items.push(heading("1   Register the desktop app", p).into());
    if google {
        items.push(body("Create a Google Cloud project and enable the Google Calendar API. In Google Auth Platform, set Branding and Audience. If the app is in testing, add your own account as a test user.",p).into());
        items.push(
            plain(
                ctx,
                "Open Google Cloud Console  ↗",
                Msg::OpenLink("https://console.cloud.google.com/"),
            )
            .into(),
        );
        items.push(heading("2   Grant read access only", p).into());
        items.push(body("Under Data Access, add the calendar.readonly scope. In Clients, create a Desktop app and download its JSON file. Choose that file here. Daymark reads the installed client ID and secret.",p).into());
        items.push(
            plain(
                ctx,
                if status != SetupStatus::Missing {
                    "Replace desktop JSON…"
                } else {
                    "Choose desktop JSON…"
                },
                Msg::File(FileKind::Google),
            )
            .is_enabled(can_change)
            .into(),
        );
    } else {
        items.push(body("In Microsoft Entra, open App registrations and select New registration. Choose the account types you use. For work and Outlook.com together, choose organizational and personal Microsoft accounts.",p).into());
        items.push(
            plain(
                ctx,
                "Open Microsoft Entra  ↗",
                Msg::OpenLink("https://entra.microsoft.com/"),
            )
            .into(),
        );
        items.push(heading("2   Configure sign-in", p).into());
        items.push(body("Under Authentication, add Mobile and desktop applications. Add http://localhost as a redirect. Under API permissions, add Microsoft Graph delegated Calendars.Read. Paste the Application (client) ID from Overview. Leave client secrets out.",p).into());
        items.push(
            field(ctx, "Application (client) ID", &app.client, Msg::Client)
                .placeholder_text("xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx")
                .is_enabled(can_change)
                .into(),
        );
        let client = Registration {
            client_id: app.client.trim().into(),
            client_secret: String::new(),
        };
        let valid = client.check(provider).is_ok();
        if !client.client_id.is_empty() && !valid {
            items.push(
                label(
                    "Use the 36-character Application (client) ID with hyphens and no braces.",
                    14.,
                    p.alert,
                )
                .text_wrapping(TextWrapping::Wrap)
                .into(),
            );
        }
        items.push(
            plain(ctx, "Save registration", Msg::Configure(provider))
                .is_enabled(can_change && valid)
                .into(),
        );
    }
    items.push(heading("3   Connect your calendar", p).into());
    items.push(body("Allow calendar reading in your browser. Daymark downloads the primary calendar first. Choose additional calendars under Accounts. Windows protects saved sign-in details and downloads for this user.",p).into());
    if ready {
        items.push(
            body(
                format!(
                    "Registration checked on this PC. Connect to verify sign-in with {}.",
                    provider.name()
                ),
                p,
            )
            .into(),
        );
    }
    if let Some(login) = app.transfer.hint(provider) {
        items.push(
            body(
                format!(
                    "Sign in with {login}. You can choose a different account in your browser."
                ),
                p,
            )
            .into(),
        );
    }
    items.push(
        available(
            ctx,
            &format!("Connect {}", provider.name()),
            Msg::Connect(provider),
            p,
            ready && app.job.is_none() && !app.profile.demo,
        )
        .into(),
    );
    if connected && !app.profile.demo {
        items.push(body("If your registration is missing or has changed, save the replacement here. Your downloads stay on this PC. You may need to reconnect each account.",p).into());
    } else if status != SetupStatus::Missing {
        items.push(
            subtle(
                ctx,
                "Remove registration…",
                Msg::Ask(Confirm::ForgetApp(provider)),
            )
            .is_enabled(can_change)
            .into(),
        );
    }
    panel(
        ctx,
        p,
        &format!("Set up {}", provider.name()),
        Page::Accounts,
        items,
    )
}
pub fn page(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    if let Page::Setup(provider) = app.page {
        return setup(app, ctx, p, provider);
    }
    if app.page == Page::Diagnostics {
        let preview = Border::new()
            .background(p.margin)
            .corner_radius(8.)
            .padding(16.)
            .content(label(&app.activity.preview, 14., p.ink).text_wrapping(TextWrapping::Wrap));
        return panel(ctx,p,"Sync diagnostics",Page::Accounts,vec![
            body("This is the entire report. It includes counts and status, without names, event details, addresses, links, file paths or sign-in data. Nothing is sent.",p).into(),
            preview.into(),
            row(8.,(action(ctx,"Save report…",Msg::File(FileKind::Report),p),plain(ctx,"Refresh preview",Msg::Page(Page::Diagnostics)))).into()
        ]);
    }
    let busy = app.job.is_some();
    let mut items = progress(app, ctx, p);
    if let Page::Choose(id) = app.page {
        let Some(account) = app.account(id) else {
            return panel(ctx, p, "Calendar selection", Page::Accounts, items);
        };
        items.push(body(format!("{} · Choose up to 50 calendars. Changes take effect after a successful download. Unchecking a calendar removes its saved copy from this PC.",account.label),p).into());
        let missing = account
            .sources
            .iter()
            .filter(|old| {
                account.selected.contains(&old.id) && !app.sources.iter().any(|c| c.id == old.id)
            })
            .map(|old| old.name.as_str())
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            items.push(
                label(
                    format!("Unavailable   ·   {}", missing.join(", ")),
                    14.,
                    p.alert,
                )
                .text_wrapping(TextWrapping::Wrap)
                .into(),
            );
            items.push(body("Daymark kept your last download. Apply and sync removes these calendars from this PC after the new download succeeds. Go back to keep your current copy.",p).into());
        }
        if app.selected.is_empty() {
            items.push(body("No calendars selected. Applying will leave this account connected with no downloaded appointments.",p).into());
        }
        items.push(
            row(
                8.,
                (
                    available(
                        ctx,
                        "Apply and sync",
                        Msg::SaveSelection,
                        p,
                        !busy && app.provider_pause(id).is_none(),
                    ),
                    plain(ctx, "Rediscover calendars", Msg::Discover(id))
                        .is_enabled(!busy && app.provider_pause(id).is_none()),
                ),
            )
            .into(),
        );
        let counts = account.counts();
        for source in &app.sources {
            let source_id = source.id.clone();
            let count = counts
                .get(source.local(id).id.as_str())
                .copied()
                .unwrap_or(0);
            let detail = if account.selected.contains(&source_id) {
                format!("{count} item{}", if count == 1 { "" } else { "s" })
            } else {
                "Available".into()
            };
            items.push(
                Grid::new()
                    .columns([L::STAR, L::Auto])
                    .children((
                        check(
                            ctx,
                            &source.name,
                            app.selected.contains(&source_id),
                            move |v| Msg::SwitchSource(source_id.clone(), v),
                        )
                        .is_enabled(!busy),
                        label(detail, 13., p.subtle)
                            .grid_column(1)
                            .vertical_alignment(V::Center),
                    ))
                    .into(),
            );
        }
        return panel(ctx, p, "Choose calendars", Page::Accounts, items);
    }
    if app.profile.demo {
        items.push(body("Sample calendar   ·   Try Google and Microsoft with offline examples. Sync now moves an appointment. Choose calendars to add a second calendar. Open Daymark normally for live connections.",p).into());
    }
    items.push(body("Read your calendars together and keep an offline copy on this PC. Only you can approve access in your browser. Daymark requests no calendar write permission.",p).into());
    items.push(provider_card(Provider::Google, app, ctx, p));
    items.push(provider_card(Provider::Microsoft, app, ctx, p));
    super::migration::suggestions(app, ctx, p, &mut items);
    if !app.profile.demo {
        items.push(heading("Automatic updates", p).into());
        items.push(
            flag(
                ctx,
                &format!(
                    "Refresh every {} minutes while Daymark runs",
                    accounts::INTERVAL
                ),
                app.options.sync,
                Msg::Automatic,
            )
            .is_enabled(!app.profile.demo)
            .into(),
        );
        if app.options.sync {
            items.push(
                check(
                    ctx,
                    "Allow automatic refresh on metered connections",
                    app.options.metered,
                    Msg::Metered,
                )
                .into(),
            );
            if let Some(reason) = app.paused {
                items.push(strong(format!("Updates paused   ·   {reason}"), 14., p.alert).into());
            }
            items.push(body("Automatic updates pause offline, when roaming, near a data limit, on low battery or in energy saver. Sync now requests an immediate refresh.",p).into());
        }
        items.push(body("Each successful update covers the past three months and the next fifteen months. A failed sync keeps the previous complete download.",p).into());
    }
    let mut tools = vec![plain(ctx, "Preview sync report", Msg::Page(Page::Diagnostics)).into()];
    if let Some(attempt) = &app.activity.last {
        tools.push(body(attempt.summary(), p).into());
    }
    items.push(column(8., tools).into());
    if !app.accounts.is_empty() {
        items.push(rule(p).into());
        items.push(
            row(
                18.,
                (
                    strong(
                        if app.profile.demo {
                            "Sample accounts"
                        } else {
                            "Connected accounts"
                        },
                        18.,
                        p.ink,
                    ),
                    plain(ctx, "Sync all", Msg::RefreshAll).is_enabled(!busy),
                ),
            )
            .into(),
        );
    }
    for account in &app.accounts {
        let id = account.id;
        items.push(
            strong(
                format!("{}   ·   {}", account.label, account.provider.name()),
                16.,
                p.ink,
            )
            .into(),
        );
        items.push(
            body(
                format!(
                    "{} calendar{}   ·   {} appointment{}   ·   Last sync {}\n{} through {} UTC",
                    account.selected.len(),
                    if account.selected.len() == 1 { "" } else { "s" },
                    account.events.len(),
                    if account.events.len() == 1 { "" } else { "s" },
                    account
                        .refreshed
                        .with_timezone(&app.display)
                        .format("%b %-d, %H:%M"),
                    account.start.format("%b %-d, %Y"),
                    (account.end - Span::days(1)).format("%b %-d, %Y")
                ),
                p,
            )
            .into(),
        );
        if let Some(changes) = app.activity.changes.get(&id) {
            items.push(body(format!("Last download   ·   {}", changes.summary()), p).into());
        }
        let pause = app.provider_pause(id);
        let configured = app.profile.demo || app.registrations.get(account.provider).ready();
        let ready = !busy && pause.is_none() && configured;
        if let Some(issue) = app.issues.get(&id) {
            let problem = match &issue.problem {
                Problem::Busy(_) => "The provider asked Daymark to slow down.".to_string(),
                other => other.message(),
            };
            items.push(
                label(problem, 14., p.alert)
                    .text_wrapping(TextWrapping::Wrap)
                    .into(),
            );
            if matches!(issue.problem, Problem::SignIn) {
                items.push(body("Reconnect with the original account to keep its calendar choices and saved events.",p).into());
            }
        }
        if !configured
            || app
                .issues
                .get(&id)
                .is_some_and(|f| matches!(f.problem, Problem::Registration))
        {
            items.push(
                plain(
                    ctx,
                    "Review registration",
                    Msg::Page(Page::Setup(account.provider)),
                )
                .into(),
            );
        }
        if let Some(at) = pause {
            items.push(
                body(
                    format!("Sync available after {}.", at.format("%b %-d at %H:%M:%S")),
                    p,
                )
                .into(),
            );
        }
        if let Some(at) = app.next_attempt(id) {
            let next = if at <= app.now {
                "Waiting for the next check".to_string()
            } else {
                format!(
                    "Next check around {} at {}",
                    at.format("%b %-d"),
                    app.clock(at.time())
                )
            };
            items.push(body(next, p).into());
        }
        let mut buttons = vec![
            plain(ctx, "Sync now", Msg::Refresh(id))
                .is_enabled(ready)
                .into(),
            plain(
                ctx,
                if app.pending_sources.contains_key(&id) {
                    "Review calendars"
                } else {
                    "Choose calendars"
                },
                Msg::Choose(id),
            )
            .is_enabled(!busy)
            .into(),
        ];
        if !app.profile.demo && account.primary().is_some() {
            buttons.push(
                plain(ctx, "Reconnect", Msg::Reconnect(id))
                    .is_enabled(ready)
                    .into(),
            );
        }
        buttons.push(
            subtle(ctx, "Disconnect…", Msg::Ask(Confirm::Disconnect(id)))
                .is_enabled(!busy)
                .into(),
        );
        items.push(row(8., buttons).into());
        items.push(subtle(ctx, "Calendar reminders", Msg::Page(Page::Reminders)).into());
        items.push(rule(p).into());
    }
    for &id in &app.broken {
        items.push(body("Windows could not open this protected cache. You can remove this connection and sign in again.",p).into());
        items.push(
            plain(
                ctx,
                "Remove damaged connection…",
                Msg::Ask(Confirm::Disconnect(id)),
            )
            .is_enabled(!busy)
            .into(),
        );
    }
    panel(ctx, p, "Calendar accounts", Page::Calendar, items)
}
