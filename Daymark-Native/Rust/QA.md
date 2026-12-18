# Daymark 0.16 Windows checks

## What has been exercised locally

The development machine runs Windows 11 x64 with Windows App Runtime 2.x. The optimized executable loaded Microsoft.UI.Xaml. The module check found no WebView2 loader, WPF or .NET runtime in that process. This is an unsigned local preview. A second PC and a clean installation still need testing.

| Area | Observed in the preview |
| --- | --- |
| Start and close | Opened the Paper week, closed with the title bar and Alt+F4, cancelled the first prompt, chose the tray and reopened the same window. An unsaved draft survived reopening. Reset the close preference and quit. |
| Navigation | Used the native view menu and shortcuts, switched views and display zones, opened a second Tokyo clock, tried a narrow window and opened the calendar drawer. |
| Editing | Moved a timed event to another day, resized a one-hour event to 90 minutes, moved an all-day event, and used Undo. A December 31 draft crossed into January. Attempting to leave a dirty draft offered a choice. |
| Planning | Used task estimates, Find time, conflict checking and a draft that could be cancelled before booking. |
| Accounts | Tried fictional Google and Microsoft calendars. Checked choosing calendars, updating, read-only event details, disabled example links, protected local storage and explicit opt-in reminders. |
| Transfer | Reviewed a fictional account suggestion, local calendar file and preference. The sample does not scan installed apps. Reviewed and restored a local profile with sample connections and undid the restore. |

## Reproduce the checks

1. Keep the original app and backup. Open the extracted folder and run `.\Daymark.exe --test-calendar`. This profile persists independently of the regular profile. Try **Settings → Getting started**.
2. Choose **Accounts**. Try both samples. Select a second calendar and sync. Open a meeting. Check that the provider copy has no edit or delete action. Hide and show it in the sidebar. Use **Sync now** to move a sample meeting. Check **Last download** and open **Preview sync report**. Save the report and compare it with the preview. It should contain counts and status without names, addresses, event details or links.
3. In Week, create a local repeating event. Change a single occurrence, undo and redo. Create a task with an estimate and schedule a free slot. Choose a calendar set. Save a local profile and review the restore counts. Undo the restore.
4. Set **When I close Daymark** to ask. Leave a draft open, close the window and cancel. Try the tray, relaunch with the same switch, check the draft and quit from Settings.
5. Developers can run `cargo test --locked --workspace --no-fail-fast`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and `cargo fmt --all --check` from the Rust workspace. Test the sibling Engine with `cargo test --manifest-path ../Engine/Cargo.toml --locked`.
6. For a disposable end-to-end check, run `(Start-Process .\Daymark.exe -ArgumentList '--smoke' -Wait -PassThru).ExitCode`. Zero means all built-in checks completed. This drives the WinUI message loop. It suppresses real alert banners, checks the reminder dispatch path, tests tray restore, quits and removes its temporary profile.

## Performance on the development PC

Three optimized runs with 10,000 synthetic appointments, motion enabled and rapid paging on this PC produced the following measurements. Run `Start-Process .\Daymark.exe -ArgumentList '--benchmark' -RedirectStandardOutput .\benchmark.json -Wait` for a fresh measurement. It takes about 2½ minutes and uses a disposable profile.

| Measurement | Run 14 | Run 15 | Run 16, packaged |
| --- | ---: | ---: | ---: |
| First window callback | 309 ms | 327 ms | 465 ms |
| Week page, median | 17.15 ms | 17.73 ms | 26.78 ms |
| Visible idle, one logical core | 0.05% | 0.00% | 0.02% |
| Tray idle, one logical core | 0.00% | 0.05% | 0.02% |
| Private memory while visible | 165.3 MiB | 173.4 MiB | 167.3 MiB |

First callback includes the calendar load after the fixture was created. Page time ends at the next dispatcher callback. These measurements do not measure pixels on screen. The earlier WPF harness used different boundaries. Each idle interval lasts about 65 seconds. Windows rounds small CPU samples. An earlier build sometimes stayed above 12% of a core after rapid paging. Moving dynamic fills out of animated button backgrounds resolved that symptom in these runs. Memory and live sync still warrant profiling on other devices.

## Outstanding checks

- With your own test registrations, use disposable Google, personal Microsoft and work or school calendars where allowed. Sign in, refresh, restart, add a calendar, move an event in the provider's app, remove a calendar, revoke consent and reconnect. Check that the previous complete download stays available after failure. Confirm that declining sign-in preserves it. Keep credentials and calendar data private.
- Confirm Windows notification delivery, sleep and wake, network changes, power saver, mixed display scaling, Narrator and high contrast. Test real application discovery only with consent on a suitable profile.
- Windows Application Control has blocked some unsigned development tools and individual test executables on this machine. A blocked test did not run. Leave protections enabled. A passing smoke check does not establish live provider behavior or compatibility on a second PC.
