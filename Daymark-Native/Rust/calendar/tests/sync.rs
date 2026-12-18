use chrono::{TimeZone, Utc};
use daymark_calendar::{
    oauth::{self, Registration},
    sync::*,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeSet, VecDeque},
    time::Duration,
};
use uuid::Uuid;

struct Script {
    replies: RefCell<VecDeque<Response>>,
    urls: RefCell<Vec<String>>,
}
fn response(status: u16, v: Value) -> Response {
    Response {
        status,
        body: v.to_string().into_bytes().into(),
        retry_after: None,
    }
}
impl Script {
    fn new(pages: Vec<Value>) -> Self {
        Self {
            replies: RefCell::new(pages.into_iter().map(|v| response(200, v)).collect()),
            urls: RefCell::new(vec![]),
        }
    }
    fn run(&self, p: Provider, selected: Option<&BTreeSet<String>>) -> Result<Account> {
        snapshot(
            self,
            "testing",
            SyncPlan {
                account: Uuid::from_u128(44),
                provider: p,
                label: "",
                selected,
                now: Utc.with_ymd_and_hms(2026, 12, 15, 10, 0, 0).unwrap(),
            },
            |_, _, _| {},
        )
    }
}
impl Transport for Script {
    fn send(&self, request: Request<'_>) -> Result<Response> {
        match request {
            Request::Read { url, bearer, .. } => {
                assert_eq!(bearer, "testing");
                self.urls.borrow_mut().push(url.into());
            }
            Request::Token { provider, form } => {
                assert!(form.contains("grant_type=refresh_token"));
                if provider == Provider::Microsoft {
                    assert!(!form.contains("client_secret"));
                    assert!(form.contains("Calendars.Read") && !form.contains("ReadWrite"));
                } else {
                    assert!(form.contains("client_secret="));
                }
            }
        }
        self.replies
            .borrow_mut()
            .pop_front()
            .ok_or(Problem::Network)
    }
}
fn google_list() -> Value {
    json!({"items":[{"id":"me+a/b@example.org","summary":"Personal","primary":true}]})
}
fn google_day() -> Value {
    json!({"id":"bb","summary":"Away","start":{"date":"2026-12-16"},"end":{"date":"2026-12-18"}})
}
fn graph_list() -> Value {
    json!({"value":[{"id":"work","name":"Work","isDefaultCalendar":true,"owner":{"address":"me@example.org"}}]})
}
fn appointment() -> Value {
    json!({"id":"m1","subject":"Planning","start":{"dateTime":"2026-12-14T16:00:00.0000000","timeZone":"UTC"},"end":{"dateTime":"2026-12-14T17:00:00.0000000","timeZone":"UTC"},"originalStartTimeZone":"Central Standard Time","location":{"displayName":"Studio"},"bodyPreview":"Read agenda"})
}
#[test]
fn google_paged_catalog_and_expanded_instances() {
    let mut list = google_list();
    list["nextPageToken"] = json!("x+/=&");
    let script = Script::new(vec![
        list,
        json!({"items":[{"id":"hidden","hidden":true},{"id":"a","summary":"Travel"}]}),
        json!({"items":[google_day(),{"id":"deleted","status":"cancelled"}],"nextPageToken":"x?="}),
        json!({"items":[{"id":"timed","summary":"Team","start":{"dateTime":"2026-12-16T18:00:00+01:00","timeZone":"Europe/Rome"},"end":{"dateTime":"2026-12-16T19:00:00+01:00"}}]}),
    ]);
    let a = script.run(Provider::Google, None).unwrap();
    assert_eq!(a.events.len(), 2);
    assert_eq!(a.sources.len(), 2);
    assert_eq!(a.selected.len(), 1);
    assert_eq!(a.events[0].end.date().to_string(), "2026-12-18");
    assert!(a.events[0].all_day && a.events[0].start_utc.is_none());
    assert_eq!(
        a.events[1].start_utc.unwrap().to_rfc3339(),
        "2026-12-16T17:00:00+00:00"
    );
    let urls = script.urls.borrow();
    assert!(urls[1].ends_with("pageToken=x%2B%2F%3D%26"));
    assert!(urls[2].contains("me%2Ba%2Fb%40example.org/events?singleEvents=true"));
    assert!(
        urls[2].contains("2026-09-15T00%3A00%3A00Z")
            && urls[2].contains("2028-03-15T00%3A00%3A00Z")
    );
    assert!(urls[3].ends_with("pageToken=x%3F%3D"));
}
#[test]
fn graph_pagination_and_windows_time_zones() {
    let next = "https://graph.microsoft.com/v1.0/me/calendarView/delta?$skiptoken=x%3D";
    let mut all = appointment();
    all["isAllDay"] = json!(true);
    all["id"] = json!("all");
    all["start"]["dateTime"] = json!("2026-12-16T06:00:00");
    all["end"]["dateTime"] = json!("2026-12-18T06:00:00");
    let script = Script::new(vec![
        graph_list(),
        json!({"value":[appointment()],"@odata.nextLink":next}),
        json!({"value":[all,{"isCancelled":true,"id":"cancel"}],"@odata.deltaLink":"https://graph.microsoft.com/v1.0/me/calendarView/delta?$deltatoken=next"}),
    ]);
    let a = script.run(Provider::Microsoft, None).unwrap();
    assert_eq!(a.label, "me@example.org");
    assert_eq!(a.events.len(), 2);
    assert_eq!(a.events[0].location, "Studio");
    assert_eq!(a.events[0].start.to_string(), "2026-12-14 10:00:00");
    assert_eq!(a.events[1].start.to_string(), "2026-12-16 00:00:00");
    assert!(a.events[1].start_utc.is_none());
    assert_eq!(script.urls.borrow()[2], next);
    assert_eq!(a.counts()[a.calendars().next().unwrap().id.as_str()], 2);
}
#[test]
fn rejects_third_party_wrong_path_and_cyclic_continuations_before_request() {
    for link in [
        "http://graph.microsoft.com/v1.0/me/calendars?$top=1",
        "https://graph.microsoft.com:8080/v1.0/me/calendars?more",
        "https://api.example.org/v1.0/me/calendars?more",
        "https://graph.microsoft.com/v1.0/me/messages?more",
        "https://graph.microsoft.com@evil.test/v1.0/me/calendars?more",
        "https://graph.microsoft.com/v1.0/me/calendars?more#fragment",
        "https://graph.microsoft.com/v1.0/me/calendars?$top=100",
    ] {
        let script = Script::new(vec![json!({"value":[],"@odata.nextLink":link})]);
        assert_eq!(
            script.run(Provider::Microsoft, None).unwrap_err(),
            Problem::InvalidPage
        );
        assert_eq!(script.urls.borrow().len(), 1);
    }
}
#[test]
fn interrupted_second_page_is_never_a_success() {
    let pages = Script::new(vec![
        google_list(),
        json!({"items":[google_day()],"nextPageToken":"more"}),
    ]);
    assert_eq!(pages.run(Provider::Google, None), Err(Problem::Network));
    let missing = Script::new(vec![google_list(), json!({})]);
    assert_eq!(missing.run(Provider::Google, None), Err(Problem::Response));
    let empty = Script::new(vec![google_list(), json!({"items":[]})]);
    assert!(empty.run(Provider::Google, None).unwrap().events.is_empty());
}
#[test]
fn cancelled_removed_duplicate_and_moved_instances() {
    let mut moved = google_day();
    moved["summary"] = json!("New location");
    let pages = Script::new(vec![google_list(), json!({"items":[google_day(),moved]})]);
    let snapshot = pages.run(Provider::Google, None).unwrap();
    assert_eq!(snapshot.events.len(), 1);
    assert_eq!(snapshot.events[0].title, "New location");
    let removed = Script::new(vec![
        google_list(),
        json!({"items":[google_day(),{"id":"bb","status":"cancelled"}]}),
    ]);
    assert!(
        removed
            .run(Provider::Google, None)
            .unwrap()
            .events
            .is_empty()
    );
    let moved_again = Script::new(vec![google_list(), json!({"items":[google_day()]})]);
    assert_eq!(
        snapshot.events[0].id,
        moved_again.run(Provider::Google, None).unwrap().events[0].id
    );
}
#[test]
fn selections_are_respected_and_provider_retries_are_bounded() {
    let s = Script::new(vec![graph_list()]);
    assert_eq!(
        s.run(
            Provider::Microsoft,
            Some(&BTreeSet::from(["missing".into()]))
        ),
        Err(Problem::Selection)
    );
    let s = Script::new(vec![graph_list()]);
    assert!(
        s.run(Provider::Microsoft, Some(&BTreeSet::new()))
            .unwrap()
            .events
            .is_empty()
    );
    assert_eq!(s.urls.borrow().len(), 1);
    let mut r = response(429, json!({"message":"private error"}));
    r.retry_after = Some("123".into());
    assert_eq!(
        r.ensure_success(),
        Err(Problem::Busy(Duration::from_secs(123)))
    );
    assert_eq!(
        response(401, json!({})).ensure_success(),
        Err(Problem::SignIn)
    );
    assert_eq!(
        response(403, json!({})).ensure_success(),
        Err(Problem::Permission)
    );
}
#[test]
fn reject_floating_provider_times_and_ambiguous_or_skipped_clocks() {
    for at in ["2026-03-08T02:30:00", "2026-11-01T01:15:00"] {
        let mut item = appointment();
        item["start"] = json!({"timeZone":"Central Standard Time","dateTime":at});
        let page = Script::new(vec![graph_list(), json!({"value":[item]})]);
        assert_eq!(page.run(Provider::Microsoft, None), Err(Problem::TimeZone));
    }
    let page = Script::new(vec![
        google_list(),
        json!({"items":[{"id":"f","start":{"dateTime":"2026-12-16T09:00:00"},"end":{"dateTime":"2026-12-16T11:00:00"}}]}),
    ]);
    assert_eq!(page.run(Provider::Google, None), Err(Problem::TimeZone));
}
#[test]
fn google_named_wall_times_include_distinct_arrival_zones_and_dst_edges() {
    let parse = |from: &str, zone: &str| {
        let event = json!({"id":"ride",
            "start":{"dateTime":from,"timeZone":zone},
            "end":{"dateTime":"2026-12-16T13:00:00","timeZone":"America/New_York"}});
        Script::new(vec![google_list(), json!({"items":[event]})]).run(Provider::Google, None)
    };
    let events = parse("2026-12-16T09:00:00", "America/Chicago")
        .unwrap()
        .events;
    assert_eq!(
        events[0].start_utc.unwrap().to_rfc3339(),
        "2026-12-16T15:00:00+00:00"
    );
    assert_eq!(
        events[0].end_utc.unwrap().to_rfc3339(),
        "2026-12-16T18:00:00+00:00"
    );
    assert_eq!(events[0].end.to_string(), "2026-12-16 12:00:00");
    for at in ["2026-03-08T02:30:00", "2026-11-01T01:15:00"] {
        assert_eq!(parse(at, "America/Chicago"), Err(Problem::TimeZone));
    }
    assert_eq!(
        parse("2026-12-16T09:00:00", "Unknown/Local"),
        Err(Problem::TimeZone)
    );
}
#[test]
fn refresh_rotation_and_missing_refresh_token() {
    let ms = Registration {
        client_id: Uuid::new_v4().to_string(),
        client_secret: String::new(),
    };
    let google=Registration::google_file(br#"{"installed":{"client_id":"example.apps.googleusercontent.com","client_secret":"test"}}"#).unwrap();
    assert!(Registration::google_file(br#"{"web":{}}"#).is_err());
    assert!(Registration::default().check(Provider::Microsoft).is_err());
    let script = Script::new(vec![
        json!({"token_type":"bearer","access_token":"test","refresh_token":"new"}),
        json!({"token_type":"Bearer","access_token":"test"}),
    ]);
    let a = oauth::refresh(&script, Provider::Microsoft, &ms, "old").unwrap();
    assert_eq!(&*a.refresh, "new");
    let b = oauth::refresh(&script, Provider::Google, &google, "original").unwrap();
    assert_eq!(&*b.refresh, "original");
}
#[test]
fn oauth_uses_real_loopback_pkce_state_and_read_only_scopes() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    use std::{io::Write, net::TcpStream};
    struct Login {
        challenge: RefCell<String>,
    }
    impl Transport for Login {
        fn send(&self, req: Request<'_>) -> Result<Response> {
            let Request::Token { form, .. } = req else {
                panic!("Only token exchange expected")
            };
            let parts: std::collections::HashMap<_, _> =
                form_urlencoded::parse(form.as_bytes()).collect();
            assert_eq!(parts["code"], "demo+123");
            assert_eq!(
                *self.challenge.borrow(),
                URL_SAFE_NO_PAD.encode(Sha256::digest(parts["code_verifier"].as_bytes()))
            );
            Ok(response(
                200,
                json!({"access_token":"demo","token_type":"Bearer","refresh_token":"rotating"}),
            ))
        }
    }
    for provider in [Provider::Google, Provider::Microsoft] {
        let login = Login {
            challenge: RefCell::new(String::new()),
        };
        let registration = match provider {
            Provider::Microsoft => Registration {
                client_id: Uuid::new_v4().to_string(),
                client_secret: String::new(),
            },
            Provider::Google => Registration {
                client_id: "dev.apps.googleusercontent.com".into(),
                client_secret: "only_test".into(),
            },
        };
        let result = oauth::connect(&login, provider, &registration, |url| {
            let parts: std::collections::HashMap<_, _> =
                form_urlencoded::parse(url.split_once('?').unwrap().1.as_bytes()).collect();
            assert_eq!(parts["code_challenge_method"], "S256");
            *login.challenge.borrow_mut() = parts["code_challenge"].to_string();
            assert_eq!(
                parts["scope"],
                if provider == Provider::Google {
                    "https://www.googleapis.com/auth/calendar.readonly"
                } else {
                    "offline_access https://graph.microsoft.com/Calendars.Read"
                }
            );
            assert!(!url.contains("only_test"));
            let uri = parts["redirect_uri"].parse::<http::Uri>().unwrap();
            let host = uri.authority().unwrap().as_str();
            for query in [
                "state=wrong&code=invalid".to_string(),
                format!("code=invalid&state={}&state=other", parts["state"]),
                format!("state={}&code=demo%2B123", parts["state"]),
            ] {
                let mut s = TcpStream::connect(("127.0.0.1", uri.port_u16().unwrap())).unwrap();
                write!(s, "GET /?{query} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(&*result.refresh, "rotating");
    }
}
fn refresh_run(script: &Script, previous: &Account, days: i64) -> Result<Account> {
    let plan = SyncPlan {
        account: previous.id,
        provider: previous.provider,
        label: "",
        selected: Some(&previous.selected),
        now: previous.refreshed + chrono::Duration::days(days),
    };
    refresh_checked(
        script,
        "testing",
        plan,
        Some(previous),
        |_| Ok(()),
        |_, _, _| {},
    )
}
fn google_cache() -> Account {
    let mut extra = google_day();
    extra["id"] = json!("cc");
    let mut base = google_day();
    base["hangoutLink"] = json!("https://meet.google.com/abc-defg-hij");
    let script = Script::new(vec![
        google_list(),
        json!({"items":[base,extra],"nextSyncToken":"sample+/%="}),
    ]);
    script.run(Provider::Google, None).unwrap()
}
const GRAPH_DELTA: &str =
    "https://graph.microsoft.com/v1.0/me/calendarView/delta?$deltatoken=abc%2B%3D";
#[test]
fn google_incremental_pages_move_remove_keep_and_rebase_the_window() {
    let previous = google_cache();
    let mut extra = google_day();
    extra["id"] = json!("extra");
    let script = Script::new(vec![
        google_list(),
        json!({"items":[extra],"nextPageToken":"page2"}),
        json!({"items":[{"id":"bb","status":"cancelled"}],"nextSyncToken":"second"}),
    ]);
    let synced = refresh_run(&script, &previous, 0).unwrap();
    assert_eq!(synced.events.len(), 2);
    assert!(synced.links.is_empty());
    assert_eq!(previous.links.len(), 1);
    assert!(script.urls.borrow()[1].contains("syncToken=sample%2B%2F%25%3D"));
    assert!(!script.urls.borrow()[1].contains("timeMin"));
    assert!(script.urls.borrow()[2].ends_with("syncToken=sample%2B%2F%25%3D&pageToken=page2"));
    extra["start"]["date"] = json!("2029-01-01");
    extra["end"]["date"] = json!("2029-01-02");
    let script = Script::new(vec![
        google_list(),
        json!({"items":[extra],"nextSyncToken":"third"}),
    ]);
    let synced = refresh_run(&script, &synced, 0).unwrap();
    assert_eq!(synced.events.len(), 1);
    assert!(script.urls.borrow()[1].contains("syncToken=second"));
    let script = Script::new(vec![
        google_list(),
        json!({"items":[],"nextSyncToken":"fourth"}),
    ]);
    let synced = refresh_run(&script, &synced, 1).unwrap();
    assert!(synced.events.is_empty());
    assert!(script.urls.borrow()[1].contains("timeMin="));
}
#[test]
fn google_expired_cursor_discards_partial_changes_and_restarts_with_full_read() {
    let previous = google_cache();
    let script = Script::new(vec![
        google_list(),
        json!({"items":[{"id":"bb","status":"cancelled"}],"nextPageToken":"second"}),
    ]);
    script
        .replies
        .borrow_mut()
        .push_back(response(410, json!({})));
    script.replies.borrow_mut().push_back(response(
        200,
        json!({"items":[google_day()],"nextSyncToken":"fresh"}),
    ));
    let synced = refresh_run(&script, &previous, 0).unwrap();
    assert_eq!(synced.events.len(), 1);
    assert_eq!(previous.events.len(), 2);
    assert!(script.urls.borrow()[3].contains("timeMin="));
    let partial = Script::new(vec![google_list(), json!({"items":[]})]);
    assert_eq!(
        refresh_run(&partial, &previous, 0),
        Err(Problem::InvalidPage)
    );
}
#[test]
fn graph_delta_pages_reuse_exact_cursor_and_prune_removed_instances() {
    let mut meeting = appointment();
    meeting["onlineMeeting"] =
        json!({"joinUrl":"https://teams.microsoft.com/l/meetup-join/19%3ameeting_a/0?context=x"});
    meeting["webLink"] = json!("https://outlook.office.com/owa/?itemid=sample");
    let script = Script::new(vec![
        graph_list(),
        json!({"value":[meeting],"@odata.deltaLink":GRAPH_DELTA}),
    ]);
    let first = script.run(Provider::Microsoft, None).unwrap();
    let links = &first.links[&first.events[0].id];
    assert!(links.url(Destination::Teams).is_some() && links.url(Destination::Outlook).is_some());
    assert!(links.url(Destination::Meet).is_none());
    let mut changed = appointment();
    changed["subject"] = json!("Moved");
    let script = Script::new(vec![
        graph_list(),
        json!({"value":[changed],"@odata.deltaLink":GRAPH_DELTA}),
    ]);
    let second = refresh_run(&script, &first, 0).unwrap();
    assert_eq!(script.urls.borrow()[1], GRAPH_DELTA);
    assert_eq!(second.events[0].title, "Moved");
    assert!(second.links.is_empty());
    let script = Script::new(vec![
        graph_list(),
        json!({"value":[{"id":"m1","@removed":{"reason":"deleted"}}],"@odata.deltaLink":GRAPH_DELTA}),
    ]);
    assert!(refresh_run(&script, &second, 0).unwrap().events.is_empty());
    let bad = Script::new(vec![
        graph_list(),
        json!({"value":[],"@odata.deltaLink":"https://other.example.test/?$deltatoken=x"}),
    ]);
    assert_eq!(refresh_run(&bad, &second, 0), Err(Problem::InvalidPage));
}
#[test]
fn graph_additional_calendars_use_full_view_and_primary_falls_back_when_unsupported() {
    let mut list = graph_list();
    list["value"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"team","name":"Team"}));
    let script = Script::new(vec![list]);
    script.replies.borrow_mut().extend([
        response(400, json!({})),
        response(200, json!({"value":[appointment()]})),
        response(200, json!({"value":[]})),
    ]);
    let account = script
        .run(
            Provider::Microsoft,
            Some(&BTreeSet::from(["work".into(), "team".into()])),
        )
        .unwrap();
    assert_eq!(account.events.len(), 1);
    let urls = script.urls.borrow();
    assert!(urls[1].contains("/me/calendarView/delta?"));
    assert!(urls[2].contains("/calendars/work/calendarView?"));
    assert!(urls[3].contains("/calendars/team/calendarView?"));
}
#[test]
fn meeting_links_use_structured_fields_and_exact_hosts_only() {
    let good = google_cache();
    let link = good.links.values().next().unwrap();
    assert_eq!(
        link.url(Destination::Meet),
        Some("https://meet.google.com/abc-defg-hij")
    );
    assert!(!format!("{:?}", good.updates).contains("sample"));
    assert!(!format!("{link:?}").contains("meet.google.com"));
    for url in [
        "http://meet.google.com/xyz",
        "https://meet.google.com.example.test/xyz",
        "https://meet.google.com@example.test/xyz",
        "https://meet.google.com:8443/xyz",
        "https://meet.google.com/abc\"hello",
        "https://meet.google.com/\nxyz",
        "file:///C:/foo",
    ] {
        let mut base = google_day();
        base["hangoutLink"] = json!(url);
        base["description"] = json!("https://meet.google.com/abc");
        let script = Script::new(vec![google_list(), json!({"items":[base]})]);
        assert!(script.run(Provider::Google, None).unwrap().links.is_empty());
    }
}
#[test]
fn google_only_schedules_supported_popups_and_reloads_changed_defaults() {
    let mut list = google_list();
    list["items"][0]["defaultReminders"] =
        json!([{"method":"popup","minutes":30},{"method":"email","minutes":10}]);
    let mut day = google_day();
    day["reminders"] = json!({"useDefault":true});
    day["transparency"] = json!("transparent");
    let mut other = day.clone();
    other["id"] = json!("second");
    other["reminders"] = json!({"useDefault":false,"overrides":[
        {"method":"email","minutes":0},{"method":"popup","minutes":-3},
        {"method":"popup","minutes":20},{"method":"popup","minutes":10}]});
    let mut third = other.clone();
    third["id"] = json!("third");
    third["reminders"] = json!({"overrides":[{"method":"popup","minutes":40320}]});
    let page = json!({"items":[day,other,third],"nextSyncToken":"first"});
    let first = Script::new(vec![list.clone(), page.clone()])
        .run(Provider::Google, None)
        .unwrap();
    let mut values = first
        .events
        .iter()
        .map(|e| e.reminder_minutes)
        .collect::<Vec<_>>();
    values.sort();
    assert_eq!(values, [None, Some(10), Some(30)]);
    assert!(first.events.iter().all(|e| e.show_as_free));
    list["items"][0]["defaultReminders"][0]["minutes"] = json!(15);
    let changed = Script::new(vec![list, page]);
    let next = refresh_run(&changed, &first, 0).unwrap();
    assert!(next.events.iter().any(|e| e.reminder_minutes == Some(15)));
    assert!(!changed.urls.borrow()[1].contains("syncToken"));
}
#[test]
fn graph_changes_clear_disabled_reminders_and_honor_free_time() {
    let mut item = appointment();
    item["showAs"] = json!("free");
    item["isReminderOn"] = json!(true);
    item["reminderMinutesBeforeStart"] = json!(0);
    let page = json!({"value":[item],"@odata.deltaLink":GRAPH_DELTA});
    let first = Script::new(vec![graph_list(), page])
        .run(Provider::Microsoft, None)
        .unwrap();
    assert!(first.events[0].show_as_free);
    assert_eq!(first.events[0].reminder_minutes, Some(0));
    item["isReminderOn"] = json!(false);
    item["showAs"] = json!("tentative");
    let next = Script::new(vec![
        graph_list(),
        json!({"value":[item],"@odata.deltaLink":GRAPH_DELTA}),
    ]);
    let next = refresh_run(&next, &first, 0).unwrap();
    assert_eq!(first.events[0].id, next.events[0].id);
    assert!(!next.events[0].show_as_free);
    assert_eq!(next.events[0].reminder_minutes, None);
}
#[test]
fn quota_rejections_are_retryable_and_permission_failures_are_distinct() {
    for reason in [
        "userRateLimitExceeded",
        "rateLimitExceeded",
        "quotaExceeded",
    ] {
        let mut reply = response(
            403,
            json!({"error":{"errors":[{"reason":reason}],"message":"private calendar"}}),
        );
        reply.retry_after = Some("245".into());
        assert_eq!(
            reply.ensure_success(),
            Err(Problem::Busy(Duration::from_secs(245)))
        );
    }
    for value in [
        json!({}),
        json!({"error":{"errors":[{"reason":"insufficientPermissions"}],"message":"rateLimitExceeded"}}),
    ] {
        assert_eq!(
            response(403, value).ensure_success(),
            Err(Problem::Permission)
        );
    }
}
#[test]
fn instant_markers_survive_sync_midnight_layout_search_and_free_time() {
    use chrono_tz::UTC;
    use daymark_calendar::{
        model,
        planning::Window,
        search::{Field, Query, Range},
    };
    let hidden = Default::default();
    let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 15).unwrap();
    for provider in [Provider::Google, Provider::Microsoft] {
        let mut marker = appointment();
        marker["subject"] = json!("Bell");
        marker["summary"] = json!("Bell");
        marker["start"] = json!({"dateTime":"2026-09-15T00:00:00Z","timeZone":"UTC"});
        marker["end"] = marker["start"].clone();
        let mut morning = marker.clone();
        morning["id"] = json!("noon");
        morning["start"]["dateTime"] = json!("2026-09-15T12:30:00Z");
        morning["end"] = morning["start"].clone();
        let pages = match provider {
            Provider::Microsoft => vec![
                graph_list(),
                json!({"value":[marker,morning],"@odata.deltaLink":GRAPH_DELTA}),
            ],
            Provider::Google => vec![google_list(), json!({"items":[marker,morning]})],
        };
        let account = Script::new(pages).run(provider, None).unwrap();
        let items = model::visible(&account.events, date, 1, UTC, &hidden).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|e| e.is_marker()));
        assert!(
            model::visible(&account.events, date.pred_opt().unwrap(), 1, UTC, &hidden)
                .unwrap()
                .is_empty()
        );
        let shown = items
            .iter()
            .map(|e| model::project(e, UTC))
            .collect::<Vec<_>>();
        let layout = model::layout(&shown, date).unwrap();
        assert_eq!(layout.len(), 2);
        assert_eq!(layout[0].start, 0.);
        let matches = Query {
            text: "Bell",
            calendar: None,
            field: Field::Title,
            range: Some(Range {
                first: date,
                days: 1,
            }),
            anchor: date,
            display: UTC,
            hidden: &hidden,
        }
        .find(account.events.iter())
        .unwrap();
        assert_eq!(matches.total, 2);
        let window = Window {
            first: date,
            days: 1,
            start_minute: 720,
            end_minute: 780,
            length: 60,
            weekends: true,
            all_day_busy: true,
            display: UTC,
        };
        assert_eq!(
            window
                .find(account.events.iter(), &hidden, account.start)
                .unwrap()
                .len(),
            1
        );
        let mut local = items[0].clone();
        local.calendar_id = "personal".into();
        assert!(local.validate().is_err());
    }
}
#[test]
fn retry_budget_is_separate_from_a_provider_pause_and_user_action() {
    let mut account = google_cache();
    let now = account.refreshed;
    let mut previous = None;
    for minutes in [1, 2, 4, 8, 16, 32, 60, 60] {
        let retry = Failure::after(previous.as_ref(), Problem::Network, now);
        assert_eq!(
            retry.automatic,
            Some(now + chrono::Duration::minutes(minutes))
        );
        assert!(retry.blocked_until(now).is_none());
        previous = Some(retry);
    }
    let busy = Failure::after(
        previous.as_ref(),
        Problem::Busy(Duration::from_secs(4200)),
        now,
    );
    let resume = now + chrono::Duration::minutes(70);
    assert_eq!(busy.automatic, Some(resume));
    assert_eq!(busy.blocked_until(now), Some(resume));
    assert_eq!(busy.blocked_until(resume), None);
    let saved = serde_json::to_vec(&busy).unwrap();
    assert_eq!(serde_json::from_slice::<Failure>(&saved).unwrap(), busy);
    for problem in [
        Problem::SignIn,
        Problem::Registration,
        Problem::Permission,
        Problem::Selection,
        Problem::Limit,
        Problem::WrongAccount,
        Problem::Declined,
    ] {
        let pause = Failure::after(Some(&busy), problem, resume);
        assert_eq!(refresh_due(&account, Some(&pause), resume), None);
        assert!(pause.blocked_until(resume).is_none());
        assert_eq!(
            Failure::after(Some(&pause), Problem::Timeout, resume).attempts,
            1
        );
    }
    assert_eq!(
        refresh_due(&account, None, now),
        Some(now + chrono::Duration::minutes(15))
    );
    let corrected = now - chrono::Duration::hours(2);
    assert_eq!(refresh_due(&account, None, corrected), Some(corrected));
    account.selected.clear();
    assert_eq!(refresh_due(&account, None, resume), None);
}

#[test]
fn device_changes_match_stable_ids_instead_of_event_order() {
    let old = google_cache();
    assert!(old.events.len() >= 2);
    let mut updated = old.clone();
    updated.events.reverse();
    assert_eq!(Changes::between(Some(&old), &updated), Changes::default());
    let mut replacement = updated.events.pop().unwrap();
    replacement.id = Uuid::new_v4();
    updated.events[0].location.push_str(" updated");
    updated.events.push(replacement);
    let changes = Changes::between(Some(&old), &updated);
    assert_eq!(
        changes,
        Changes {
            added: 1,
            updated: 1,
            removed: 1
        }
    );
    assert_eq!(Changes::between(None, &old).added, old.events.len());
    assert_eq!(
        changes.summary(),
        "1 added, 1 updated, 1 removed from this PC"
    );
    updated.id = Uuid::new_v4();
    assert_eq!(
        Changes::between(Some(&old), &updated).added,
        updated.events.len()
    );
}
#[test]
fn granted_scopes_must_include_the_requested_read_only_calendar_access() {
    for provider in [Provider::Google, Provider::Microsoft] {
        let client = match provider {
            Provider::Google => Registration {
                client_id: "trial.apps.googleusercontent.com".into(),
                client_secret: "example".into(),
            },
            Provider::Microsoft => Registration {
                client_id: Uuid::new_v4().to_string(),
                client_secret: String::new(),
            },
        };
        let allowed = match provider {
            Provider::Google => "https://www.googleapis.com/auth/calendar.readonly",
            Provider::Microsoft => "Calendars.Read",
        };
        let additional = match provider {
            Provider::Google => "https://www.googleapis.com/auth/calendar.events",
            Provider::Microsoft => "Calendars.ReadWrite",
        };
        let grant = |scope: Value| {
            let script = Script::new(vec![
                json!({"token_type":"Bearer","access_token":"a","refresh_token":"b","scope":scope}),
            ]);
            oauth::refresh(&script, provider, &client, "previous")
        };
        assert!(grant(json!(allowed)).is_ok());
        assert!(grant(json!(format!("openid profile {allowed}"))).is_ok());
        if provider == Provider::Microsoft {
            assert!(
                grant(json!(
                    "https://graph.microsoft.com/Calendars.Read User.Read offline_access"
                ))
                .is_ok()
            );
        }
        for denied in [
            "",
            "offline_access",
            "calendar.readonly",
            "Calendars.ReadWrite",
            &format!("{allowed} {additional}"),
            "https://example.test/Calendars.Read",
        ] {
            assert!(matches!(grant(json!(denied)), Err(Problem::Permission)));
        }
        assert!(matches!(grant(Value::Null), Err(Problem::Response)));
        assert!(matches!(grant(json!([allowed])), Err(Problem::Response)));
        for (status, code, expected) in [
            (401, "invalid_client", Problem::Registration),
            (400, "access_denied", Problem::Permission),
            (400, "invalid_grant", Problem::SignIn),
            (400, "temporarily_unavailable", Problem::Service(503)),
        ] {
            let script = Script::new(vec![]);
            script.replies.borrow_mut().push_back(response(
                status,
                json!({"error":code,"error_description":"never show this"}),
            ));
            assert_eq!(
                oauth::refresh(&script, provider, &client, "previous").err(),
                Some(expected)
            );
        }
    }
}

#[test]
fn a_registration_change_cannot_erase_a_provider_pause() {
    let now = Utc::now();
    let until = now + chrono::Duration::minutes(20);
    let busy = Failure::after(None, Problem::Busy(Duration::from_secs(1200)), now);
    let reconnect = Failure::after(
        Some(&busy),
        Problem::SignIn,
        now + chrono::Duration::minutes(1),
    );
    assert_eq!(reconnect.blocked_until(now), Some(until));
    assert_eq!(reconnect.automatic, None);
    let repaired = reconnect
        .after_repair(now + chrono::Duration::minutes(5))
        .unwrap();
    assert_eq!(repaired.automatic, Some(until));
    assert_eq!(repaired.limited_until, Some(until));
    assert!(reconnect.after_repair(until).is_none());
    assert_eq!(busy.after_repair(now), Some(busy.clone()));
    let retry = Failure::after(
        Some(&reconnect),
        Problem::Network,
        now + chrono::Duration::minutes(3),
    );
    assert_eq!(retry.automatic, Some(until));
    let done = Failure::after(Some(&retry), Problem::SignIn, until);
    assert!(done.limited_until.is_none());
}
