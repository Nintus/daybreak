# Daymark for Windows · 0.16 preview

The Paper layout pairs the selected day and its calendar list with a seven-day timeline. Daymark is a Windows desktop executable built in Rust with WinUI 3. The UI uses Microsoft's [Windows Reactor preview](https://docs.rs/windows-reactor/0.101.0/windows_reactor/). The executable uses the installed Windows App Runtime. The previous WPF app and its profile remain separate.

## Try Daymark

1. Use a Windows 11 x64 PC with the x64 **Microsoft Windows App Runtime 2.x**, version 2.6.4 or newer in the 2.x line. Check installed versions in Settings → Apps or with `Get-AppxPackage Microsoft.WindowsAppRuntime.2`. Microsoft provides [runtime downloads](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/downloads). This preview is unsigned. Leave Windows protections enabled if a program is blocked.
2. Extract the full package. Open **Daymark.exe** for an empty calendar. In PowerShell, `.\Daymark.exe --test-calendar` opens a separate, persistent sample calendar.
3. In the sample choose **Settings → Accounts → Try Google sample** or **Try Microsoft sample**. These are offline examples. They cannot sign in or send requests. **Choose calendars** adds a second calendar. **Sync now** moves one appointment. Try hiding a calendar or disconnecting an example.
4. When you first close the window, choose **Keep in tray** to keep reminders and refresh running, **Quit Daymark** to stop, or **Cancel** to decide later. Opening the app again restores the tray window. Right-click the tray icon to quit. Reset the choice in **Settings → When I close Daymark**. Daymark does not set itself to start with Windows.

## Connect Google or Microsoft

The open-source preview needs your own desktop registrations. Set them up once in **Settings → Accounts** in the regular app. Keep JSON files, tokens and screenshots containing credentials off GitHub and chat. Use only the provider’s own browser page for sign-in. Real-account verification is pending.

### Google Calendar

1. In [Google Cloud Console](https://console.cloud.google.com/), create or select a project. Enable **Google Calendar API**.
2. Under **Google Auth Platform**, set Branding and Audience. If using external testing, add the account as a test user. Under Data Access, use `https://www.googleapis.com/auth/calendar.readonly`.
3. Under Clients create a **Desktop app**, download its JSON, and keep the file private. In Daymark select **Set up** under Google Calendar, then **Choose desktop JSON**. The app reads the installed client ID and secret. Provider URLs in the file are ignored.
4. Choose **Connect Google** and complete browser consent. The [Google native app flow](https://developers.google.com/identity/protocols/oauth2/native-app) returns to a temporary local address. Test registrations can require frequent reauthorization.

### Microsoft Outlook

1. In [Microsoft Entra](https://entra.microsoft.com/) open **App registrations → New registration**. To cover both Microsoft 365 and personal Outlook accounts choose organizational directories and personal Microsoft accounts.
2. Under **Authentication** add **Mobile and desktop applications** and `http://localhost` as the redirect URI. Leave client secrets out.
3. Under **API permissions** add delegated Microsoft Graph `Calendars.Read`. Your organization may require administrator consent.
4. Copy the Application (client) ID from Overview. In Daymark’s Microsoft **Set up** page paste the ID and save it. Choose **Connect Microsoft** and complete the [browser sign-in](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow). This build targets Microsoft's public cloud.

**Accounts** shows whether each registration is missing, ready to use or needs repair. Daymark checks that Windows can open the registration and that the details match the provider. Only signing in can confirm the provider accepts them. If you see **Repair**, save the original desktop registration again. The previous calendar download stays available.

### What sync does

- Daymark uses browser authorization with PKCE and a short-lived loopback listener. It requests read access and offline refresh. When the provider returns a list of granted permissions, Daymark checks it before using the token and rejects calendar write access. Calendar requests use HTTPS GET. The only POST requests are to the provider's own token endpoint.
- Daymark requires a primary calendar to identify a new connection. It saves that calendar first. Use **Choose calendars → Apply and sync** to keep up to 50 per connection. Unchecking one there removes its saved events on the next successful sync. The sidebar only changes visibility.
- Refresh covers a rolling window from three months before the current UTC date through the day before the date fifteen months ahead. Complete downloads include expanded recurring instances. See [Google Events](https://developers.google.com/workspace/calendar/api/v3/reference/events/list) and [Graph calendarView](https://learn.microsoft.com/en-us/graph/api/calendar-list-calendarview). Later refreshes reuse [Google sync tokens](https://developers.google.com/workspace/calendar/api/guides/sync) and [Microsoft Graph delta links](https://learn.microsoft.com/en-us/graph/api/event-delta?view=graph-rest-1.0) for the default Outlook calendar. Additional Outlook calendars use a complete window download. Daymark rebuilds the window when the UTC date advances or a cursor expires. Push updates, calendar writes, invitation replies and shared-delegation permissions are outside this preview.
- A successful refresh replaces the account's previous snapshot. A failure or cancellation before saving retains the last completed copy. A rotated refresh token may be saved earlier so it remains usable. Provider throttling can postpone the next request. **Reconnect** checks the primary calendar identity before replacing a connection.
- Automatic refresh checks roughly every 15 minutes while Daymark is running, including in the tray. Updates pause offline, in energy saver, on low battery, while roaming or near a data limit. Metered connections require opt-in. Turn off automatic refresh in Accounts or use **Sync now**. **Disconnect** removes the local token and saved download. To revoke the grant as well, use your provider's account settings.
- **Last download** shows changes to the copy on this PC in the current session. A removal can mean an event moved outside the window or a calendar was unchecked. **Preview sync report** freezes a text summary with app version, counts, timing and error categories. Review the exact text before saving. Daymark never sends the report.
- Transient failures slow down automatic retries from one minute to one hour. A longer provider pause takes priority even across app restarts. See [Google request limits](https://developers.google.com/workspace/calendar/api/guides/quotas) and [Microsoft throttling](https://learn.microsoft.com/en-us/graph/throttling). Sign-in and access problems pause automatic retries. Replacing a desktop registration requires confirmation. If the client ID changed, use **Reconnect** on each affected account and sign in with the same account. The last download stays available.
- Windows [Data Protection](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) protects registration data, refresh tokens, retry status and account downloads for the current Windows user. Local calendar files, visibility preferences, reminder dispositions and manual exports are ordinary local files. Keep the entire profile private.

## Local planning

- Use Day, Week, Month, Agenda, Work Week, a two-to-seven-day range or Year. Choose the first day of the week, display zone and optional second clock in Settings. Work Week shows Monday through Friday.
- Double-click free time to start a draft at the nearest quarter-hour below the pointer. Drag up or down through an empty part of a day to choose the start and end. Review and save to add it. Drag local appointments to move them, drag the bottom edge to change the end, or move all-day entries between dates. Right-click an event for actions, or open its details with the keyboard. Select a time zone or leave it blank for a floating time. All-day ranges use an inclusive last day in the editor and an exclusive end date in storage.
- In Month, the button beside the month name switches between appointment titles and an overview of counts and calendar colors. Choose a date in the overview or **+ more** in the detailed view to reveal the full schedule. This choice is also in **Settings → Calendar display**.
- Quick Add opens a draft for review. Try `Lunch tomorrow at noon for 45m` or `Focus next Monday at 9am every week remind 15m before`. Use the editor for notes, locations, repeats and reminders.
- In **Tasks**, give tasks a list, deadline, priority and estimated duration. **Find time** checks the next seven days in your working hours against the calendars you select. Review a proposed local event before saving. A task's time block and due date are independent. Calendar sets can include a task list.
- Local reminders support snoozing and dismissal. Reminders for connected calendars are off by default. Opt in per calendar under **Settings → Reminders**. Daymark uses the closest supported popup or Outlook reminder. Provider notifications can still appear separately. All-day reminders count from 9 AM in the device zone. Tray notifications omit event details and depend on Windows notification settings. When Daymark is closed completely, it does no background work.
- Choose **Paper**, **Glacier**, **Clay**, **Horizon**, **Tide**, **Ink** (pure black), **Windows** or **Custom** in Settings. Choose an accent and a light or dark background for Custom.
- Shortcuts include Ctrl+1 through Ctrl+7 for the seven views in the order above, Ctrl+Shift+T for Tasks, Ctrl+P to find time, Ctrl+Left/Right for navigation, Ctrl+T for today, Ctrl+G for a date, Ctrl+N for an event, Ctrl+Q for Quick Add, Ctrl+F for search, Ctrl+R to sync, Ctrl+S to save a draft and Ctrl+Z/Y for local undo and redo.

## Data and migration

The profiles are `%LOCALAPPDATA%\DaymarkWinUI\Calendar` and `%LOCALAPPDATA%\DaymarkWinUI\TestCalendar`. The app locks the selected profile while open. Local saves use temporary files and replacement. The previous valid local file is retained as `calendar.json.bak`. Up to 20 local changes can be undone in the current session.

**Settings → Import & backup → Save profile** saves local calendars, repeat rules, tasks and named calendar sets. You can include appearance, time zones, working hours and event defaults. Keep this JSON file private. **Review profile** shows counts and asks before replacing local data. The app preserves a recovery copy in `recovery/before-restore.json`. Connected calendars, sign-ins, network and alert switches, and the close preference stay on this PC. A damaged calendar opens a recovery screen with the option to retry or restore a valid copy.

**Import from other apps** looks for sign-in suggestions from Fantastical, classic Outlook and Thunderbird when you start a scan. Daymark can also find supported settings and local .ics files from Fantastical and Thunderbird. Choose what to import, then review it. An imported account still needs your sign-in. iCloud suggestions can be saved for later. The sample uses fictional results.

To bring over a 0.15 calendar, save a JSON backup in the previous app. In the new app choose **Settings → Import & backup → Review backup**. Review the counts before restoring. This replaces local calendars and tasks, leaving connections separate. Save a separate backup of the destination first. The JSON format preserves repeat rules, changes to individual occurrences, reminders and linked tasks. Settings and online connections are separate. Older Windows apps may reject data written by newer versions.

Use **Review .ics file** for compatible UTF-8 calendar exports. This copies appointments into the default local calendar. Previously imported UIDs in the same destination are skipped. Meeting invitations, attachments, attendees and alarms are not transferred. A file with unsupported date or repeat semantics is rejected before saving. Calendar export expands repeating events into separate appointments. Keep a JSON backup to preserve the full local model.

## Build and test from the repository

Run these commands in `Daymark-Native/Rust`. For the Windows app use x64 Rust (MSVC, 1.95 or newer), Visual Studio C++ Build Tools and the Windows SDK resource compiler. The UI dependency is pinned because its API is in preview. Running the GUI requires the runtime described above. Packaging adds the icon and Windows version resource. Use Developer PowerShell with the SDK resource compiler for MSVC, or LLVM-MinGW with `llvm-rc` and `llvm-cvtres` on PATH for GNU. Plain Cargo builds use the default Windows icon.

```powershell
cargo test --locked -p daymark-calendar
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run --locked -p daymark-winui -- --smoke
cargo run --locked -p daymark-winui -- --test-calendar
./Build-Windows.ps1
```

The smoke test uses a disposable profile and synthetic data. See [Windows checks](QA.md) for the device checklist, performance measurements and remaining live tests. Packaging creates an unsigned folder under `artifacts/daymark-winui`. Use `-Output` for a different, empty folder. The portable calendar crate and the existing `Daymark-Native/Engine` library can be tested independently on Linux. The Windows package excludes personal data and the previous client.

The build collects license texts from the locked crates and Rust toolchain. The checked-in notice files come from the [SPDX Unicode data license](https://github.com/spdx/license-list-data/blob/main/text/Unicode-DFS-2016.txt) and [MinGW-w64](https://github.com/mingw-w64/mingw-w64/blob/master/COPYING).
