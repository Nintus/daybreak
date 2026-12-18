# Daymark

Daymark is an open-source calendar built for Windows first. The [0.16 Windows preview](Daymark-Native/Rust/README.md) uses Rust and WinUI 3 with the Paper layout, a portable Rust calendar engine and separate local and sample profiles. The [0.15 WPF app](Daymark-Native/README.md) is still available for comparison and migration.

The Rust preview supports offline calendars, seven views, Quick Add, reminders, tasks, conflict checks, time planning, calendar sets, imports and backups. Google and Microsoft connections are read-only. [Account setup](Daymark-Native/Rust/README.md#connect-google-or-microsoft) needs your own desktop registrations. Offline examples exercise both providers. Tests with real registrations are pending.

See the [Windows checks](Daymark-Native/Rust/QA.md) and [near-term backlog](Daymark-Native/docs/NEAR_TERM_BACKLOG.md) for progress, limits and remaining work.

## Downloads

The [releases page](https://github.com/Nintus/daybreak/releases) describes the capabilities of each published preview. Development-branch features may be newer than the latest release. Current Windows builds are **unsigned** and can be blocked by Smart App Control.

## Code signing policy

Read the [code signing policy](Daymark-Native/docs/CODE_SIGNING.md), [privacy policy](Daymark-Native/docs/PRIVACY.md), and [SignPath readiness checklist](Daymark-Native/docs/SIGNPATH_READINESS.md). SignPath acceptance and signing integration are pending; no certificate or sponsorship is claimed.

## Development and license

See the [Rust build instructions](Daymark-Native/Rust/README.md#build-and-test-from-the-repository) for the Windows preview. The [earlier Windows client](Daymark-Native/README.md#build-on-windows) uses the .NET 10 SDK. `Daymark-Source/` contains the earlier web/Electron prototype and is reference material for the Windows-first direction.

Daymark's own source, including the native client, is licensed under the [MIT License](LICENSE). Third-party components retain their own licenses and notices. Packaged builds include the applicable runtime notices.
