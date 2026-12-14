# Privacy policy — native Windows preview

This policy describes the Daymark v0.15 Windows preview, including optional read-only Google and Microsoft connections, local app migration, reminders and tasks.

The optional Rust library computes repeat dates and timeline columns within the app. It receives day numbers, numeric repeat rules and appointment start and end positions. Titles, notes, locations and account credentials stay outside this interface. The library performs no file or network operations. The development benchmarks generate synthetic appointments in a separate test folder.

## Calendar data

The current client stores event titles, dates/times, timezones/UTC instants for anchored timed events, locations and notes locally in `%LOCALAPPDATA%\DaymarkNative\calendar.json`. The previous successful save is `calendar.json.bak`. Migration from version 1 also preserves `calendar.json.v1.bak`. The optional `--test-calendar` profile instead stores synthetic QA data in `TestCalendar` beside the executable. These files are not encrypted by Daymark; access depends on your Windows account and device protections.

The native client implements no analytics, advertising, automatic crash uploads or automatic updater. Local calendar use does not require network access. Connecting an account opens your system browser for Google or Microsoft authorization. Manual refresh sends authenticated calendar-list and event queries to that provider. Authentication libraries also contact provider token endpoints when obtaining or refreshing credentials. Daymark does not send calendar data to a Daymark server.

Quick Add parses the phrase on the device. Event reminder offsets are part of the local calendar. `reminder-state.json` stores event identifiers and reminder timestamps for snoozes and dismissals beside that calendar. The reminder window displays event titles on the current Windows desktop. Enable **Keep running after closing** to keep the app and its reminders active in the Windows notification area.

Task titles, due dates, notes, completion state, and time-block links are part of the local calendar and native backups. Named sets and visibility preferences live in `calendar-sets.json` beside the calendar. A linked time block is a calendar event. Its event fields can be included in an `.ics` export.

## Connected accounts

Connection metadata, selected calendars, date coverage, downloaded events and original provider payloads are stored locally in `accounts.sqlite` beside your local calendar. Provider payloads can include attendee, organizer, meeting link, invitation and description details beyond the displayed projection. This cache is not encrypted by Daymark; access depends on Windows/device protections. It is separate from local event backups and undo history. Connected events are read-only in this preview; Daymark makes no calendar-write API requests.

OAuth application settings and token caches live in the `credentials` subfolder, protected with Windows DPAPI for the current Windows user. They are not included in JSON backup exports or application packages. Never share that directory. Your account password is entered on the provider's sign-in page and is not collected by Daymark. Provider authorization, consent and account policies are handled by Google or Microsoft.

Refresh is manual, covers a bounded date range and retains the previous cache on failure. There is no periodic polling or background service. Disconnect removes that connection's local cache and saved tokens; it does not remove server calendar events or revoke the provider's authorization grant. Authorization can be revoked through the provider's account controls. See [account setup and sync behavior](ACCOUNT_SETUP.md).

## Backups and sharing

**Import from another app** reads selected calendar exports and scans known Fantastical/Thunderbird application folders and classic Outlook profile registry metadata. It discovers account names, usernames/email addresses, server origins and compatible preferences. It does not open password databases, read other apps' OAuth token/credential stores, start Outlook, fetch subscriptions, or send migration data over the network. Source apps and files are never modified. Private calendar databases (Fantastical, Thunderbird local.sqlite, Outlook PST/OST and new Outlook caches) are not converted.

The preview stays in memory until Import selected. Selected identities are saved as plaintext `imported-accounts.json` beside the local calendar; it includes account name, login, provider, source app and server origin. Server paths, queries, fragments and embedded URL credentials are discarded. Profiles are separate from connected-account credentials and JSON calendar backups. Remove profile in Calendar accounts deletes that draft, without touching the source app or any connected account. Completing sign-in with a matching identity removes the draft; a different identity leaves it available for another attempt. Appearance and default event-duration preferences are stored separately; calendar Undo affects imported events only. See [import behavior](IMPORT.md).

Save backup writes a complete JSON calendar to the location you choose. Restore reads a chosen file and asks before replacing current calendar data. A location inside a cloud-synced folder may be uploaded by that folder's service; Daymark does not control that service. Backup files contain event details, so review them before sharing.

When reporting a problem, use synthetic events or redact calendar details and personal paths from screenshots, logs and backups. The app does not automatically send issue reports. Information you choose to post on GitHub is handled under [GitHub's privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## Builds and removal

Downloading releases and obtaining .NET development dependencies involve GitHub or Microsoft's services, separately from running the offline calendar. The packaged .NET runtime and Windows remain subject to their own terms and settings. No signing-provider service is currently called by the app; any future build-signing integration operates on software artifacts, not users' calendars.

The portable preview installs no background service or startup registration. To remove it, use **File → Exit** or **Quit Daymark** in the tray, then remove its extracted app folder. Personal calendar data remains in the location above; make a backup before removing that data separately. Test-calendar data lives inside its build folder and should be backed up before that folder is removed.
