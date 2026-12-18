use base64::Engine;
use daymark_calendar::migration::{Discovery, Service, email};

#[test]
fn binary_fantastical_fixture_reads_only_the_identity() {
    // Previously checked in as a synthetic export by the Windows 0.15 tests.
    let bytes=base64::engine::general_purpose::STANDARD.decode("YnBsaXN0MDDSAQIDDlJzMVJzMtUEBQYHCAkKCwwNVE5hbWVYUGFzc3dvcmRZU2VydmVyVVJMVFR5cGVYVXNlcm5hbWVkAEMAYQBmAOldZG8tbm90LWltcG9ydF8QMmh0dHBzOi8vY2FsZGF2LmljbG91ZC5jb20vcHJpdmF0ZT90b2tlbj1ub3QtY29waWVkVmNhbGRhdl8QEnBlcnNvbkBleGFtcGxlLmNvbdIHCA8QWWZsZXhpYml0c18QGHN1YnNjcmlwdGlvbkBleGFtcGxlLmNvbQgNEBMeIyw2O0RNW5CXrLG7AAAAAAAAAQEAAAAAAAAAEQAAAAAAAAAAAAAAAAAAANY=").unwrap();
    let mut found = Discovery::default();
    found.fantastical(&bytes);
    assert!(!found.incomplete);
    assert_eq!(found.people.len(), 1);
    assert_eq!(found.people[0].login, "person@example.com");
    assert_eq!(found.people[0].service, Service::ICloud);
    let saved = serde_json::to_string(&found.people).unwrap();
    for word in [
        "do-not-import",
        "Password",
        "not-copied",
        "subscription",
        "https:",
    ] {
        assert!(!saved.contains(word));
    }
    for i in 0..bytes.len() {
        let mut broken = Discovery::default();
        broken.fantastical(&bytes[..i]);
        assert!(broken.people.is_empty());
    }
}
#[test]
fn imported_settings_are_supported_literals_only() {
    let mut found = Discovery::default();
    found.fantastical_settings(
        r#"<key>DefaultEventDuration</key> <integer>2700</integer>
        <key>LightThemeFile</key><string>dark.theme</string>
        <key>DarkThemeFile</key><string>dark.theme</string>"#,
    );
    assert_eq!(found.durations[0].1, 45);
    assert!(found.themes[0].1);
    found.fantastical_settings(r#"<key>DefaultEventDuration</key><integer>147</integer>"#);
    assert_eq!(found.durations.len(), 1);
}
#[test]
fn thunderbird_metadata_skips_subscriptions_scripts_and_network_files() {
    let mut found = Discovery::default();
    found.thunderbird(r#"
        user_pref("mail.identity.id1.useremail","USER@domain.test");
        user_pref("mail.server.id2.userName", "user@domain.test");
        user_pref("mail.server.id2.hostname", "outlook.office365.com");
        user_pref("calendar.registry.test.uri", "https://calendar.google.com/calendar/private?token=secret");
        user_pref("calendar.registry.test.username", "a+tag@example.test");
        user_pref("calendar.registry.other.uri", "file:///D:/My%20Calendars/schedule.ics");
        user_pref("calendar.registry.unsafe.uri", "file:///D:/profiles/%2e%2e/secret.ics");
        user_pref("calendar.registry.remote.uri", "file://example.test/share/foo.ics");
        user_pref("calendar.registry.notics.uri", "file:///C:/report.txt");
        user_pref("calendar.registry.mail.uri", "mailto:ignore@test.example");
        user_pref("mail.identity.id1.password","ignore@test.example");
        user_pref("extensions.activeThemeID","thunderbird-light@mozilla.org");
        user_pref("calendar.event.defaultlength", 30);
        user_pref("mail.identity.id2.useremail", getUser("bad@test.example"));
    "#);
    assert_eq!(found.people.len(), 2);
    assert!(found.people.iter().any(|p| p.service == Service::Microsoft));
    assert!(found.people.iter().any(|p| p.service == Service::Google));
    assert_eq!(found.files.len(), 1);
    assert_eq!(
        found.files[0].to_str(),
        Some("D:/My Calendars/schedule.ics")
    );
    assert_eq!(found.durations[0].1, 30);
    assert!(!found.themes[0].1);
    assert!(
        !serde_json::to_string(&found.people)
            .unwrap()
            .contains("secret")
    );
}
#[test]
fn classic_outlook_queries_only_requested_fields_and_merges_matches() {
    let mut found = Discovery::default();
    found.add("Thunderbird", "user@domain.test", "", "");
    found.outlook(|name| {
        match name {
            "Email" => "USER@domain.test",
            "Service Name" => "MSEMS",
            "SMTP Server" => "outlook.office365.com",
            _ => panic!("unexpected field"),
        }
        .into()
    });
    found.add("Outlook", "user@domain.test", "", "exchange");
    assert_eq!(found.people.len(), 1);
    assert_eq!(found.people[0].source, "Thunderbird, Outlook");
    assert_eq!(found.people[0].service, Service::Microsoft);
    found.add(
        "Thunderbird",
        "someone@example.test",
        "https://google.com.example.test",
        "caldav",
    );
    assert_eq!(found.people.last().unwrap().service, Service::CalDav);
    for s in [
        "",
        "file:///C:/path",
        "bad@host",
        "a@evil..test",
        "name\n@evil.test",
        "https://secret@server.test/",
    ] {
        assert!(!email(s));
    }
}
