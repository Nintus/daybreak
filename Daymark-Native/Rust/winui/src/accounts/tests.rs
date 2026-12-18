use super::*;
use crate::demo::provider::{SAMPLE, Sample};
use daymark_calendar::sync::{Request, Response};
use std::{cell::Cell, fs::File, path::PathBuf};

struct Fixture {
    root: PathBuf,
    lock: Option<File>,
    profile: Profile,
}
impl Fixture {
    fn open(demo: bool) -> Self {
        let root = std::env::temp_dir().join(format!("daymark-sync-{}", Uuid::new_v4()));
        let (profile, lock) = Profile::at(root.clone(), demo).unwrap();
        Self {
            root,
            profile,
            lock: Some(lock),
        }
    }
    fn run(&self, action: Action) -> Outcome {
        run(
            &self.profile,
            action,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap()
    }
    fn sync(&self, action: Action) -> Arc<Account> {
        let Outcome::Synced(a, _) = self.run(action) else {
            panic!("expected a completed download")
        };
        a
    }
}
#[test]
fn setup_requires_a_readable_registration_for_the_correct_provider() {
    let google = Registration {
        client_id: "test.apps.googleusercontent.com".into(),
        client_secret: "fictional".into(),
    };
    let microsoft = Registration {
        client_id: Uuid::new_v4().to_string(),
        client_secret: String::new(),
    };
    for (provider, valid, wrong) in [
        (Provider::Google, &google, &microsoft),
        (Provider::Microsoft, &microsoft, &google),
    ] {
        let test = Fixture::open(false);
        let profile = &test.profile;
        let state = || Registrations::load(profile).get(provider);
        let file = app_file(provider);
        assert_eq!(state(), SetupStatus::Missing);
        configure(profile, provider, valid).unwrap();
        assert_eq!(state(), SetupStatus::Ready);
        assert_eq!(
            configure(profile, provider, wrong),
            Err(Problem::Registration)
        );
        assert_eq!(state(), SetupStatus::Ready);
        profile.save_private(file, wrong).unwrap();
        assert_eq!(state(), SetupStatus::Unreadable);
        fs::write(profile.vault().join(file), b"damaged").unwrap();
        assert_eq!(state(), SetupStatus::Unreadable);
        configure(profile, provider, valid).unwrap();
        assert_eq!(state(), SetupStatus::Ready);
        let mut sample = profile.clone();
        sample.demo = true;
        assert_eq!(
            Registrations::load(&sample).get(provider),
            SetupStatus::Missing
        );
        assert!(matches!(
            read_registration(&sample, provider),
            Err(Problem::Unsupported)
        ));
        clear_registration(profile, provider).unwrap();
        assert_eq!(state(), SetupStatus::Missing);
    }
}

#[test]
fn sign_in_without_a_primary_calendar_never_saves_an_unidentified_account() {
    struct NoPrimary;
    impl Transport for NoPrimary {
        fn send(&self, request: Request<'_>) -> Result<Response> {
            let Request::Read { provider, url, .. } = request else {
                panic!()
            };
            assert!(url.contains("calendarList?") || url.contains("/me/calendars?"));
            let body = match provider {
                Provider::Google => {
                    serde_json::json!({"items":[{"id":"shared","summary":"Shared"}]})
                }
                Provider::Microsoft => {
                    serde_json::json!({"value":[{"id":"shared","name":"Shared","isDefaultCalendar":false}]})
                }
            };
            Ok(Response {
                status: 200,
                body: body.to_string().into_bytes().into(),
                retry_after: None,
            })
        }
    }
    for provider in [Provider::Google, Provider::Microsoft] {
        let test = Fixture::open(false);
        for action in [
            Action::Connect(provider),
            Action::SignIn(provider, String::new(), vec![]),
        ] {
            let token = Token {
                client: "example".into(),
                value: "fictional".into(),
            };
            let result = download(
                &test.profile,
                &NoPrimary,
                SAMPLE,
                action,
                Some(token),
                |_| {},
            );
            assert!(matches!(result, Err(Problem::Response)));
            assert!(load(&test.profile).0.is_empty());
            assert!(!test.profile.vault().try_exists().unwrap());
        }
    }
}
// The only socket is the real redirect listener on this PC. No browser,
// network provider, personal account or persistent user profile is used.
struct SignInFixture {
    provider: Provider,
    sample: Sample,
    stage: Cell<usize>,
    cancel: Arc<AtomicBool>,
    reads: Cell<u32>,
    batches: Cell<u32>,
    next_key: Cell<u32>,
}
impl SignInFixture {
    fn new(provider: Provider) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        Self {
            provider,
            sample: Sample::new(false, cancel.clone()),
            stage: Cell::new(0),
            cancel,
            reads: Cell::new(0),
            batches: Cell::new(0),
            next_key: Cell::new(0),
        }
    }

    fn browser(&self, url: &str) -> Result<()> {
        use std::{io::Write, net::TcpStream};
        let args: std::collections::HashMap<_, _> =
            form_urlencoded::parse(url.split_once('?').unwrap().1.as_bytes()).collect();
        assert_eq!(args["code_challenge_method"], "S256");
        assert!(args["code_challenge"].len() >= 43);
        assert_eq!(args["login_hint"], "trial@example.test");
        let uri = args["redirect_uri"].parse::<http::Uri>().unwrap();
        assert_eq!(
            uri.host(),
            Some(if self.provider == Provider::Google {
                "127.0.0.1"
            } else {
                "localhost"
            })
        );
        let host = uri.authority().unwrap().as_str();
        let mut s = TcpStream::connect(("127.0.0.1", uri.port_u16().unwrap())).unwrap();
        let code = if self.stage.get() == 6 {
            "error=access_denied"
        } else {
            "code=auth%2Bcode"
        };
        write!(
            s,
            "GET /?state={}&{code} HTTP/1.1\r\nHost: {host}\r\n\r\n",
            args["state"]
        )
        .unwrap();
        Ok(())
    }
}

impl Transport for SignInFixture {
    fn check(&self) -> Result<()> {
        self.sample.check()
    }
    fn send(&self, request: Request<'_>) -> Result<Response> {
        use serde_json::{Value, json};
        self.check()?;
        match request {
            Request::Token { provider, form } => {
                assert_eq!(provider, self.provider);
                let args: std::collections::HashMap<_, _> =
                    form_urlencoded::parse(form.as_bytes()).collect();
                if args["grant_type"] == "authorization_code" {
                    assert_eq!(args["code"], "auth+code");
                    assert!(!args["code_verifier"].is_empty());
                } else {
                    assert_eq!(args["grant_type"], "refresh_token");
                    assert_eq!(
                        args["refresh_token"],
                        format!("trial-key-{}", self.next_key.get())
                    );
                }
                if self.stage.get() == 4 {
                    return Ok(Response {
                        status: 400,
                        body: br#"{"error":"invalid_grant"}"#.to_vec().into(),
                        retry_after: None,
                    });
                }
                let scope = if self.stage.get() == 5 {
                    "openid"
                } else {
                    self.next_key.set(self.next_key.get() + 1);
                    match provider {
                        Provider::Google => "https://www.googleapis.com/auth/calendar.readonly",
                        Provider::Microsoft => "Calendars.Read",
                    }
                };
                if self.stage.get() == 1 {
                    self.cancel
                        .store(true, std::sync::atomic::Ordering::Release);
                }
                let token = json!({"scope":scope,"access_token":SAMPLE,"token_type":"Bearer","refresh_token":format!("trial-key-{}",self.next_key.get())});
                Ok(Response {
                    status: 200,
                    body: serde_json::to_vec(&token).unwrap().into(),
                    retry_after: None,
                })
            }
            Request::Read {
                provider,
                url,
                bearer,
            } => {
                assert_eq!(bearer, SAMPLE);
                assert_eq!(provider, self.provider);
                self.reads.set(self.reads.get() + 1);
                let google = provider == Provider::Google;
                let mut response = self.sample.send(request)?;
                let list = url.contains("calendarList?") || url.contains("/me/calendars?");
                if !list {
                    let key = if google { "items" } else { "value" };
                    let mut page: Value = serde_json::from_slice(&response.body).unwrap();
                    if url.contains("trial-page-2") {
                        self.batches.set(self.batches.get() + 1);
                        if self.stage.get() == 2 {
                            return Err(Problem::Network);
                        }
                    } else {
                        let mut first = json!({});
                        first[key] = json!([]);
                        if google {
                            first["nextPageToken"] = json!("trial-page-2");
                        } else {
                            first["@odata.nextLink"] =
                                json!(format!("{url}&$skiptoken=trial-page-2"));
                        }
                        page = first;
                    }
                    response.body = serde_json::to_vec(&page).unwrap().into();
                }
                Ok(response)
            }
        }
    }
}

#[test]
fn auth_to_restart_rotates_keys_and_preserves_last_complete_calendar() {
    for provider in [Provider::Google, Provider::Microsoft] {
        let mut f = Fixture::open(false);
        let client = match provider {
            Provider::Google => Registration {
                client_id: "test.apps.googleusercontent.com".into(),
                client_secret: "trial".into(),
            },
            Provider::Microsoft => Registration {
                client_id: Uuid::new_v4().to_string(),
                client_secret: String::new(),
            },
        };
        configure(&f.profile, provider, &client).unwrap();
        let login = SignInFixture::new(provider);
        let sign_in = || Action::SignIn(provider, "trial@example.test".into(), vec![]);
        login.stage.set(6);
        assert!(matches!(
            authorized(
                &f.profile,
                sign_in(),
                &login,
                |url| login.browser(url),
                |_| {}
            ),
            Err(Problem::Declined)
        ));
        assert_eq!(login.next_key.get(), 0);
        assert!(load(&f.profile).0.is_empty());
        login.stage.set(0);
        let Outcome::Synced(first, changes) = authorized(
            &f.profile,
            sign_in(),
            &login,
            |url| login.browser(url),
            |_| {},
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(changes.added, 1);
        assert_eq!(first.events.len(), 1);
        assert_eq!(first.selected.len(), 1);
        assert_eq!(login.batches.get(), 1);
        let id = first.id;
        let previous = fs::read(f.profile.vault().join(cache_file(id))).unwrap();
        let refresh = || {
            Action::Refresh(
                first.clone(),
                first.sources.iter().map(|s| s.id.clone()).collect(),
            )
        };
        let refresh_only =
            |_: &str| -> Result<()> { panic!("An automatic refresh must not open a browser") };
        for (stage, problem, expected_key) in [
            (1, Problem::Cancelled, 2),
            (2, Problem::Network, 3),
            (4, Problem::SignIn, 3),
            (5, Problem::Permission, 3),
        ] {
            let reads = login.reads.get();
            login.stage.set(stage);
            let result = authorized(&f.profile, refresh(), &login, refresh_only, |_| {});
            assert_eq!(result.err(), Some(problem));
            if stage != 2 {
                assert_eq!(login.reads.get(), reads);
            }
            login
                .cancel
                .store(false, std::sync::atomic::Ordering::Release);
            // Open a new profile object and reacquire its lock, without any
            // in-memory credentials or incomplete pages.
            f.lock.take();
            let (profile, lock) = Profile::at(f.root.clone(), false).unwrap();
            f.profile = profile;
            f.lock = Some(lock);
            assert_eq!(load(&f.profile).0.as_slice(), std::slice::from_ref(&first));
            assert_eq!(
                fs::read(f.profile.vault().join(cache_file(id))).unwrap(),
                previous
            );
            let stored: Token = f.profile.load_private(&token_file(id)).unwrap();
            assert_eq!(stored.value, format!("trial-key-{expected_key}"));
        }
        login.stage.set(3);
        let Outcome::Synced(all, changes) =
            authorized(&f.profile, refresh(), &login, refresh_only, |_| {}).unwrap()
        else {
            panic!()
        };
        assert_eq!(all.id, id);
        assert_eq!(changes.added, 1);
        assert_eq!(all.events.len(), 2);
        assert_eq!(all.selected.len(), 2);
        assert_eq!(load(&f.profile).0.as_slice(), std::slice::from_ref(&all));
        assert_eq!(login.next_key.get(), 4);
        disconnect(&f.profile, id).unwrap();
        assert!(load(&f.profile).0.is_empty());
        assert!(!f.profile.vault().join(token_file(id)).exists());
        assert!(!f.profile.vault().join(cache_file(id)).exists());
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.lock.take();
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn offline_profiles_select_move_cache_and_disconnect_both_providers() {
    let test = Fixture::open(true);
    let mut ids = vec![];
    for provider in [Provider::Google, Provider::Microsoft] {
        let first = test.sync(Action::Connect(provider));
        assert_eq!(first.selected.len(), 1);
        assert_eq!(first.events.len(), 1);
        assert_eq!(first.sources.len(), 2);
        assert!(!test.profile.vault().join(token_file(first.id)).exists());
        let Outcome::Catalog(id, sources) = test.run(Action::Discover(first.clone())) else {
            panic!()
        };
        assert_eq!(first.id, id);
        assert_eq!(first.sources, sources);
        let all = sources.into_iter().map(|s| s.id).collect();
        let second = test.sync(Action::Refresh(first.clone(), all));
        assert_eq!(second.events.len(), 2);
        assert_eq!(second.calendars().count(), 2);
        let moving = second
            .events
            .iter()
            .find(|e| e.id == first.events[0].id)
            .unwrap();
        assert_ne!(moving.start, first.events[0].start);
        assert_eq!(second.counts().len(), 2);
        assert!(load(&test.profile).0.contains(&second));
        let cleared = test.sync(Action::Refresh(second, Selection::new()));
        assert!(cleared.events.is_empty());
        assert!(load(&test.profile).0.contains(&cleared));
        ids.push(id);
    }
    assert_eq!(load(&test.profile).0.len(), 2);
    for id in ids {
        disconnect(&test.profile, id).unwrap();
    }
    assert!(load(&test.profile).0.is_empty());
}

struct Partial {
    sample: Sample,
    requests: Cell<u32>,
}
impl Transport for Partial {
    fn send(&self, request: Request<'_>) -> Result<Response> {
        self.requests.set(self.requests.get() + 1);
        if self.requests.get() > 2 {
            return Err(Problem::Network);
        }
        self.sample.send(request)
    }
}
#[test]
fn failed_or_cancelled_sync_leaves_existing_snapshot_unchanged() {
    let test = Fixture::open(true);
    for provider in [Provider::Google, Provider::Microsoft] {
        let first = test.sync(Action::Connect(provider));
        let path = test.profile.vault().join(cache_file(first.id));
        let bytes = fs::read(&path).unwrap();
        let both = first.sources.iter().map(|c| c.id.clone()).collect();
        let action = Action::Refresh(first.clone(), both);
        let partial = Partial {
            sample: Sample::new(true, Arc::new(AtomicBool::new(false))),
            requests: Cell::new(0),
        };
        let result = download(
            &test.profile,
            &partial,
            SAMPLE,
            action.clone(),
            None,
            |_| {},
        );
        assert!(matches!(result, Err(Problem::Network)));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let result = run(
            &test.profile,
            action,
            Arc::new(AtomicBool::new(true)),
            |_| {},
        );
        assert!(matches!(result, Err(Problem::Cancelled)));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(load(&test.profile).0.contains(&first));
    }
}

#[test]
fn sample_never_accepts_registration_or_authentication() {
    let test = Fixture::open(true);
    for provider in [Provider::Microsoft, Provider::Google] {
        let sample = Sample::new(false, Arc::new(AtomicBool::new(false)));
        assert_eq!(
            configure(&test.profile, provider, &Registration::default()),
            Err(Problem::Unsupported)
        );
        assert!(matches!(
            sample.send(Request::Token {
                provider,
                form: "ignored"
            }),
            Err(Problem::Unsupported)
        ));
        assert!(matches!(
            sample.send(Request::Read {
                provider,
                url: "ignored",
                bearer: "ignored"
            }),
            Err(Problem::Unsupported)
        ));
        assert_eq!(
            Registrations::load(&test.profile).get(provider),
            SetupStatus::Missing
        );
    }
}
#[test]
fn reconnect_matches_original_account_and_rejects_duplicate_and_wrong_sign_in() {
    let test = Fixture::open(true);
    for provider in [Provider::Google, Provider::Microsoft] {
        let first = test.sync(Action::Connect(provider));
        let all = first.sources.iter().map(|s| s.id.clone()).collect();
        let original = test.sync(Action::Refresh(first, all));
        let before = fs::read(test.profile.vault().join(cache_file(original.id))).unwrap();
        let sample = Sample::new(true, Arc::new(AtomicBool::new(false)));
        let duplicate = download(
            &test.profile,
            &sample,
            SAMPLE,
            Action::SignIn(provider, String::new(), vec![original.clone()]),
            None,
            |_| {},
        );
        assert!(matches!(duplicate, Err(Problem::Duplicate)));
        let mut other = (*original).clone();
        other.sources[0].id = "other-user".into();
        let other = Arc::new(other);
        for action in [
            Action::Refresh(other.clone(), other.selected.clone()),
            Action::Discover(other.clone()),
            Action::Reconnect(other),
        ] {
            assert!(matches!(
                download(&test.profile, &sample, SAMPLE, action, None, |_| {}),
                Err(Problem::WrongAccount)
            ));
        }
        assert_eq!(
            fs::read(test.profile.vault().join(cache_file(original.id))).unwrap(),
            before
        );
        let updated = test.sync(Action::Reconnect(original.clone()));
        assert_eq!(updated.id, original.id);
        assert_eq!(updated.selected, original.selected);
        assert_eq!(updated.calendars().count(), 2);
        assert!(load(&test.profile).0.contains(&updated));
    }
}
#[test]
fn reconnect_with_a_removed_calendar_keeps_cache_and_offers_review() {
    struct Fewer(Sample);
    impl Transport for Fewer {
        fn send(&self, request: Request<'_>) -> Result<Response> {
            let Request::Read { provider, url, .. } = request else {
                panic!("Only calendar reads expected")
            };
            let mut response = self.0.send(request)?;
            if url.contains("calendarList?") || url.contains("/me/calendars?") {
                let mut data: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
                let key = if provider == Provider::Google {
                    "items"
                } else {
                    "value"
                };
                data[key].as_array_mut().unwrap().truncate(1);
                response.body = serde_json::to_vec(&data).unwrap().into();
            }
            Ok(response)
        }
    }
    let test = Fixture::open(false);
    let offline = Sample::new(false, Arc::new(AtomicBool::new(false)));
    let fewer = Fewer(Sample::new(true, Arc::new(AtomicBool::new(false))));
    let token = |s: &str| {
        Some(Token {
            client: "example".into(),
            value: s.into(),
        })
    };
    for provider in [Provider::Google, Provider::Microsoft] {
        let Outcome::Synced(first, _) = download(
            &test.profile,
            &offline,
            SAMPLE,
            Action::Connect(provider),
            token("first"),
            |_| {},
        )
        .unwrap() else {
            panic!()
        };
        let all = first.sources.iter().map(|s| s.id.clone()).collect();
        let Outcome::Synced(both, _) = download(
            &test.profile,
            &offline,
            SAMPLE,
            Action::Refresh(first, all),
            None,
            |_| {},
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(both.events.len(), 2);
        let id = both.id;
        let cache = test.profile.vault().join(cache_file(id));
        let before = fs::read(&cache).unwrap();
        let saved = || {
            test.profile
                .load_private::<Token>(&token_file(id))
                .unwrap()
                .value
                .clone()
        };
        let paused = Action::Refresh(both.clone(), both.selected.clone());
        assert!(matches!(
            download(&test.profile, &fewer, SAMPLE, paused, None, |_| {}),
            Ok(Outcome::Review(..))
        ));
        assert_eq!(saved(), "first");
        let mut wrong = (*both).clone();
        wrong.sources[0].id = "unrelated".into();
        let invalid = download(
            &test.profile,
            &fewer,
            SAMPLE,
            Action::Reconnect(Arc::new(wrong)),
            token("different"),
            |_| {},
        );
        assert!(matches!(invalid, Err(Problem::WrongAccount)));
        assert_eq!(saved(), "first");
        let Outcome::Review(review, sources) = download(
            &test.profile,
            &fewer,
            SAMPLE,
            Action::Reconnect(both.clone()),
            token("renewed"),
            |_| {},
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(id, review);
        assert_eq!(saved(), "renewed");
        assert_eq!(sources.len(), 1);
        assert_eq!(fs::read(&cache).unwrap(), before);
        let keep = sources.into_iter().map(|s| s.id).collect();
        let Outcome::Synced(updated, _) = download(
            &test.profile,
            &fewer,
            SAMPLE,
            Action::Refresh(both, keep),
            None,
            |_| {},
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(updated.events.len(), 1);
        assert_eq!(updated.id, id);
        assert_eq!(updated.selected.len(), 1);
        assert_ne!(fs::read(&cache).unwrap(), before);
    }
}
#[test]
fn a_replaced_registration_preserves_the_download_and_requires_the_right_sign_in() {
    for provider in [Provider::Google, Provider::Microsoft] {
        let test = Fixture::open(false);
        let client = |n: u128| match provider {
            Provider::Google => Registration {
                client_id: format!("trial-{n}.apps.googleusercontent.com"),
                client_secret: format!("private-{n}"),
            },
            Provider::Microsoft => Registration {
                client_id: Uuid::from_u128(n).to_string(),
                client_secret: String::new(),
            },
        };
        let original = client(1);
        let other = client(2);
        configure(&test.profile, provider, &original).unwrap();
        let transport = Sample::new(false, Arc::new(AtomicBool::new(false)));
        let key = Token {
            client: original.client_id.clone(),
            value: "fictional-token".into(),
        };
        let Outcome::Synced(first, changes) = download(
            &test.profile,
            &transport,
            SAMPLE,
            Action::Connect(provider),
            Some(key),
            |_| {},
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(changes.added, 1);
        let id = first.id;
        let old = fs::read(test.profile.vault().join(cache_file(id))).unwrap();
        assert!(registration_matches(&test.profile, id, &original));
        configure(&test.profile, provider, &other).unwrap();
        assert!(!registration_matches(&test.profile, id, &other));
        let failure = Failure::after(None, Problem::SignIn, Utc::now());
        store_failure(&test.profile, id, Some(&failure)).unwrap();
        let stored = load(&test.profile).0.pop().unwrap();
        assert_eq!(load_failure(&test.profile, &stored), Some(failure));
        assert_eq!(
            fs::read(test.profile.vault().join(cache_file(id))).unwrap(),
            old
        );
        assert_eq!(*first, *stored);
        let bytes = fs::read(test.profile.vault().join(failure_file(id))).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("SignIn"));
        let key = Token {
            client: other.client_id.clone(),
            value: "fictional-replacement".into(),
        };
        let Outcome::Synced(updated, changes) = download(
            &test.profile,
            &transport,
            SAMPLE,
            Action::Reconnect(first),
            Some(key),
            |_| {},
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(changes, Changes::default());
        assert!(registration_matches(&test.profile, id, &other));
        assert_eq!(updated.id, id);
        store_failure(&test.profile, id, None).unwrap();
        assert_eq!(load_failure(&test.profile, &updated), None);
        disconnect(&test.profile, id).unwrap();
        assert!(!test.profile.vault().join(failure_file(id)).exists());
    }
}
