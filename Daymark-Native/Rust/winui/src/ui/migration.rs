use super::*;
use crate::app::migration::Request;
use daymark_calendar::migration::Service;

pub(super) fn suggestions(app: &Daymark, ctx: Ctx<'_>, p: Palette, items: &mut Vec<View>) {
    let state = &app.transfer;
    if state.damaged {
        items.push(body("Windows couldn’t open the sign-in suggestion list. Your existing list is preserved.",p).into());
    }
    if !state.logins.is_empty() {
        items.push(heading("Imported accounts", p).into());
        items.push(body("Only the email, provider and source were saved. Choose an account to finish connecting it.",p).into());
        for person in &state.logins {
            let mut buttons: Vec<View> = vec![];
            for provider in [Provider::Google, Provider::Microsoft] {
                if person.service.online() == Some(provider) || person.service == Service::Other {
                    let verb = if app.profile.demo {
                        "Try sample"
                    } else if app.registrations.get(provider).ready() {
                        "Sign in"
                    } else {
                        "Set up"
                    };
                    buttons.push(
                        plain(
                            ctx,
                            &format!("{verb} · {}", provider.name()),
                            Msg::Import(Request::Use(person.clone(), provider)),
                        )
                        .is_enabled(app.job.is_none())
                        .into(),
                    );
                }
            }
            if buttons.is_empty() {
                buttons.push(
                    body("Sync coming later", p)
                        .vertical_alignment(V::Center)
                        .into(),
                );
            }
            buttons.push(
                subtle(
                    ctx,
                    "Remove…",
                    Msg::Ask(Confirm::ForgetLogin(person.clone())),
                )
                .is_enabled(app.job.is_none())
                .into(),
            );
            items.push(
                column(
                    6.,
                    (
                        strong(&person.login, 16., p.ink),
                        body(
                            format!("{}   ·   From {}", person.service.name(), person.source),
                            p,
                        ),
                        row(8., buttons),
                    ),
                )
                .into(),
            );
        }
    }
    items.push(plain(ctx, "Import from other apps…", Msg::Page(Page::Migration)).into());
}

pub(super) fn page(app: &Daymark, ctx: Ctx<'_>, p: Palette) -> View {
    let state = &app.transfer;
    let mut items=vec![body(if app.profile.demo{
        "Sample mode uses fictional accounts, preferences and a calendar file. Your installed apps won’t be scanned."
    }else{
        "Look for sign-in emails in Fantastical, classic Outlook and Thunderbird on this PC. Daymark also checks Fantastical and Thunderbird for supported settings and local .ics files."
    },p).into(),
    body("Review the results before saving. Passwords, access tokens and subscription links stay out of the import. Email suggestions are protected by Windows. No sign-in starts automatically.",p).into()];
    if state.busy.is_some() {
        items.push(
            row(
                12.,
                (
                    ProgressRing::new().is_active(true).width(24.).height(24.),
                    body("Preparing the preview…", p).vertical_alignment(V::Center),
                ),
            )
            .into(),
        );
    } else {
        let title = if app.profile.demo {
            "Preview samples"
        } else if state.found.is_some() {
            "Scan again"
        } else {
            "Scan this PC"
        };
        items.push(
            row(
                10.,
                (
                    plain(ctx, title, Msg::Import(Request::Scan)),
                    plain(ctx, "Choose an .ics file…", Msg::File(FileKind::ReadIcs)),
                ),
            )
            .into(),
        );
        if let Some(found) = &state.found {
            if found.incomplete {
                items.push(body("Some data could not be read or exceeded the scan limits. You can still choose an .ics file yourself.",p).into());
            }
            if found.people.is_empty()
                && found.files.is_empty()
                && found.durations.is_empty()
                && found.themes.is_empty()
            {
                items.push(body("No supported account or calendar information was found. For new Outlook, export an .ics file or connect Microsoft directly.",p).into());
            }
            if !found.people.is_empty() {
                items.push(heading("Sign-in suggestions", p).into());
                for (i, person) in found.people.iter().enumerate() {
                    let known = app.known_login(person);
                    let status = if known {
                        "   ·   Already saved"
                    } else if person.service.online().is_none() && person.service != Service::Other
                    {
                        "   ·   List only"
                    } else {
                        ""
                    };
                    items.push(
                        check(
                            ctx,
                            &format!(
                                "{}   ·   {}   ·   {}{status}",
                                person.login,
                                person.service.name(),
                                person.source
                            ),
                            state.people.contains(&i),
                            move |v| Msg::Import(Request::Login(i, v)),
                        )
                        .is_enabled(!known && !state.damaged)
                        .into(),
                    );
                }
            }
            if !found.durations.is_empty() || !found.themes.is_empty() {
                items.push(heading("Settings", p).into());
                if !found.durations.is_empty() {
                    items.push(
                        ComboBox::new()
                            .header("New event length")
                            .selected_index(Some(state.duration))
                            .items_source(
                                std::iter::once("Keep my current setting".into()).chain(
                                    found
                                        .durations
                                        .iter()
                                        .map(|(s, n)| format!("{n} minutes · {s}")),
                                ),
                            )
                            .on_selection_changed(ctx.callback(|i: Option<usize>| {
                                Msg::Import(Request::Length(i.unwrap_or(0)))
                            }))
                            .into(),
                    );
                }
                if !found.themes.is_empty() {
                    items.push(
                        ComboBox::new()
                            .header("Appearance")
                            .selected_index(Some(state.theme))
                            .items_source(std::iter::once("Keep my current theme".into()).chain(
                                found.themes.iter().map(|(s, d)| {
                                    format!(
                                        "{} · {s}",
                                        if *d {
                                            "Horizon (dark)"
                                        } else {
                                            "Paper (light)"
                                        }
                                    )
                                }),
                            ))
                            .on_selection_changed(ctx.callback(|i: Option<usize>| {
                                Msg::Import(Request::Look(i.unwrap_or(0)))
                            }))
                            .into(),
                    );
                }
            }
            if !found.files.is_empty() {
                items.push(heading("Local calendars", p).into());
                items.push(
                    body(
                        format!(
                            "Add new appointments to {}. The original files won’t change.",
                            app.calendar_name(&app.default_calendar())
                        ),
                        p,
                    )
                    .into(),
                );
                for (i, path) in found.files.iter().enumerate() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    items.push(
                        column(
                            1.,
                            (
                                check(ctx, &name, state.files.contains(&i), move |v| {
                                    Msg::Import(Request::File(i, v))
                                }),
                                body(
                                    if app.profile.demo {
                                        "Sample calendar file".into()
                                    } else {
                                        path.to_string_lossy()
                                    },
                                    p,
                                ),
                            ),
                        )
                        .into(),
                    );
                }
            }
            items.push(
                row(
                    10.,
                    (
                        available(
                            ctx,
                            "Review import",
                            Msg::Import(Request::Review),
                            p,
                            state.any(),
                        ),
                        plain(ctx, "Cancel", Msg::Page(Page::Accounts)),
                    ),
                )
                .into(),
            );
        }
    }
    panel(ctx, p, "Import from other apps", Page::Accounts, items)
}
