# Daymark 0.15 performance and Rust preview

**The Windows interface stays native.** Daymark still uses C# and WPF. Rust generates possible repeat dates and assigns columns to overlapping appointments. The existing C# engine remains available. No calendar, account or backup format changes are needed.

## Everyday use on Windows

These are local Windows x64 results on .NET 10.0.14 with 10,000 synthetic appointments, 80 repeat rules, two calendars and animations enabled. Lower times are better. The two 0.15 columns use the same Windows app with different engines.

| Measure | 0.14 | 0.15 C# | 0.15 Rust |
| --- | ---: | ---: | ---: |
| First rendered calendar, ms | 983 | 810 | 811 |
| Month page, ms | 64.1 | 15.4 | 14.1 |
| Month page, 95th percentile, ms | 76.9 | 28.6 | 30.1 |
| Week page, ms | 193.2 | 39.9 | 39.2 |
| Day page, ms | 38.7 | 13.7 | 12.9 |
| Agenda page, ms | 29.0 | 18.3 | 16.9 |
| Month steps over 100 ms, out of 126 | 11 | 1 | 1 |
| Private memory after Month paging, MiB | 238.1 | 215.4 | 213.9 |

Most of the navigation improvement also appears with the C# fallback. Daymark reuses the month grid and timeline controls, avoids restarting transitions on rapid clicks, and converts fewer off-screen events to the display zone. Local profiles without an account database can open the calendar before setting up the account cache. Existing connected calendars still load on startup.

**Test method.** On December 14, 2026 the [Windows comparison](https://github.com/Nintus/daybreak/blob/d4d0dce1990c712a14db9902cc3be4a1c989b1fc/Daymark-Native/Build/Compare-Windows.ps1) rotated three builds through six rounds, starting 18 separate processes. The 0.14 source was `20e1900`, and the 0.15 application was `5cef92c`. Each build ran first, second and third twice. All 64 screens per process agreed on view, starting date and number of displayed events. The calendar is generated relative to the day of the test. Repeating the experiment on another date can change the workload.

Each process creates a temporary file, opens a real offscreen WPF window and uses the view and navigation controls. The first-render clock starts after generating and saving the data and stops at WPF `ContentRendered`. It includes app setup, loading, window construction and first render. Paging time covers the button action through dispatcher idle. The operating system's final screen presentation and the end of the transition are outside this measurement. Three warm-up steps precede 21 timed Month steps and nine timed steps in each other view. The table reports the median across runs of each per-run statistic, except for the total pause count. Memory includes the test harness.

**Outliers.** The slowest Rust Month step was 263 ms, including a 2.45 ms update before waiting for layout and the dispatcher. A separate six-round comparison with reduced motion recorded zero Month steps over 100 ms across 252 measurements. Median Month times there were 15.6 ms with C# and 15.2 ms with Rust. These samples are too small to establish the cause of a rare pause.

## Packaged application

The local self-contained Windows x64 packages were `20e1900` and `d4d0dce`. Each ran in a fresh temporary folder with a separate 10,000-event test calendar. The measurement checked the title and loaded modules, waited 20 seconds after the last launch and took two 20-second idle samples. The Rust library was present in the running 0.15 process.

| Measure | 0.14 | 0.15 Rust |
| --- | ---: | ---: |
| First title observed in a fresh copy, single trial | 5.13 s | 7.89 s |
| Median title time on three repeat launches | 1.11 s | 1.03 s |
| Last idle sample, private memory | 211.3 MiB | 177.5 MiB |
| Last idle sample, working set | 274.5 MiB | 247.7 MiB |
| Recorded CPU time over both idle samples | 0 s | 0 s |

The title is sampled every 50 ms and can precede the first usable frame. First-copy timings varied by seconds in repeated experiments and do not establish a cold-start improvement. Zero recorded CPU time means the samples were below the counter's resolution. These are local calendars with no connected providers, reminder delivery or open editors during sampling.

## Calendar calculations

The [five-round Windows runner comparison](https://github.com/Nintus/daybreak/actions/runs/49225863192/job/151437995337) measured the same Release harness with the previous 0.14 core and both 0.15 configurations at `1656d03`. Windows Application Control prevented a complete repeat of the standalone comparison on the local PC. The table below uses only the hosted measurements. Each cell is the median of five process medians in milliseconds.

| Workload | 0.14 | 0.15 C# | 0.15 Rust |
| --- | ---: | ---: | ---: |
| Load 10,000 saved appointments, warm cache | 44.42 | 39.52 | 39.66 |
| Week from 10,000 | 9.18 | 0.27 | 0.26 |
| Month from 10,000 | 9.32 | 0.43 | 0.45 |
| Week from 100,000 | 78.88 | 3.64 | 3.33 |
| Month from 100,000 | 80.28 | 5.47 | 5.12 |
| Common search across 100,000, first 200 hits | 191.01 | 25.71 | 25.13 |
| 512 counted series, 8,243 floating occurrences | 70.92 | 1.25 | 1.37 |
| 512 counted series, 8,243 zoned occurrences | 1,177.43 | 11.62 | 11.73 |
| 512 mostly finished series, three occurrences | 91.36 | 10.19 | 0.33 |
| Clock gaps, moved events and cancellations | 30.95 | 3.12 | 3.10 |
| Arrange 1,000 overlapping appointments | 0.49 | 0.48 | 0.19 |
| Arrange 10,000 overlapping appointments | 31.20 | 31.34 | 3.75 |

The clearest Rust-specific improvements were skipping past finished repeat schedules and assigning timeline columns on very dense days. At 20 appointments every layout implementation finished in under 0.01 ms at the median. The layout stress cases measure column calculation and ordering only. They exclude creating thousands of Windows controls. The 100,000-event inputs are in memory and do not change the 20 MB file limit.

Most range and search gains come from avoiding historical work, rejecting distant UTC instants early and retaining only the earliest 200 sorted matches. For a 100,000-event month, managed allocations fell from 43,930,672 to 819,864 bytes per operation with the Rust preview. The allocation counter covers the current .NET thread and excludes native allocations. Loading 10,000 events used about 7.5 MB of managed allocations, down from 28.4 MB. Load latency still has a long tail. The median of per-run 95th percentiles rose from 75.06 ms to 94.54 ms with the Rust preview.

The harness fixes the anchor at November 1, 2026, alternates process order, turns off .NET tiered compilation for the core comparison, and uses five warm-ups and 21 timed calls per workload. It compares every returned sequence outside the timer. All 18 workloads had matching row counts and SHA-256 digests of the complete ordered JSON results across 15 processes. Batch CPU time includes sequence checks. Results vary with system load, runtime, time-zone database, OS and hardware.

## Engine contract and recovery

- The [versioned C interface](https://github.com/Nintus/daybreak/blob/d4d0dce1990c712a14db9902cc3be4a1c989b1fc/Daymark-Native/Engine/include/daymark_engine.h) exchanges numbers in caller-owned buffers. Rust has no third-party crate dependencies, storage, UI, network or credentials. Calls are synchronous. The library does not retain pointers.
- `daymark_candidates_v1` returns ascending Gregorian day numbers for daily, weekly, monthly and yearly rules. Day zero is January 1 of year 1. Weeks start on Monday and bit zero represents Sunday. The host uses 256-date pages, keeps the original seed and advances the inclusive lower bound.
- C# resolves time-zone offsets, ambiguous and skipped local times, moved occurrences, cancellations, display zones and visibility. When gaps could affect a count limit, the host counts valid local starts from the seed. A skipped local time consumes no occurrence. A cancelled scheduled occurrence still consumes one.
- `daymark_layout_v1` receives a sorted day and assigns the lowest free column in each overlap group. A 20-minute minimum affects display only. The host retains original times and event identity.
- On startup, a Rust-enabled app loads the library from its own directory and requires both versioned functions. A missing or unloadable library or missing export selects C#. The choice lasts for the process. The host rejects malformed native responses. Automatic fallback is a load-time safeguard and cannot recover a process from a native crash.
- Check **Help → About Daymark** for the active engine. To force C# for one run, close the test app and run `cmd /c "set DAYMARK_ENGINE=managed&& Daymark.exe --test-calendar"` from the extracted application folder. A normal launch uses the package default again.

## Reproduce and verify

From `Daymark-Native`, use .NET 10, PowerShell 7 and Rust 1.85 or later with a matching host linker. On Windows x64 the hosted build uses MSVC. Build for the same operating system and architecture as the running SDK. Ordinary .NET builds omit Rust. The Rust build uses Cargo's locked offline mode. Restore the .NET packages first when building offline.

```powershell
cargo test --locked --offline --release --manifest-path Engine/Cargo.toml
dotnet run --project Tests/Daymark.Tests.csproj -c Release -- --require-managed
dotnet run --project Tests/Daymark.Tests.csproj -c Release -p:DaymarkRust=true -- --require-rust
dotnet run --project WindowsChecks/Daymark.WindowsChecks.csproj -c Release -p:DaymarkRust=true -- --require-rust
./Build/Compare-Rendering.ps1
dotnet run --project Windows/Daymark.Windows.csproj -c Release -p:DaymarkRust=true -- --test-calendar
```

The rendering check uses a temporary profile to compare the raw pixels from seven WPF screens in both engines. It includes a compact window, light, dark and OLED themes, and paging through Month and Week. The PNGs contain only the calendar controls and synthetic data. Run both engines on the same computer before comparing pixels, as Windows settings and fonts can differ.

Exit the test app before measuring. Keep the same display settings and time zone, and avoid running other CPU-heavy jobs during the comparison. Use separate output folders for distinct experiments.

```powershell
./Build/Compare-Engines.ps1 -Rounds 5
./Build/Compare-Windows.ps1 -Rounds 6
./Build/Compare-Windows.ps1 -Rounds 6 -ReducedMotion -OutputPath artifacts/performance/reduced
```

To include the earlier build, use a separate copy of the 0.14 source at `20e1900b7e11cb5512bccb7b01ddd3e7a00dee3d`. Set `$old` to its `Daymark-Native` directory.

```powershell
dotnet build "$old/Core/Daymark.Core.csproj" -c Release
./Build/Compare-Engines.ps1 -BaselineCore "$old/Core/bin/Release/net10.0/Daymark.Core.dll" -Rounds 5
./Build/Compare-Windows.ps1 -BaselineWindows "$old/Windows/Daymark.Windows.csproj" -Rounds 6
```

Each script produces JSON for individual runs and a summary CSV. The Windows script also saves a row per run. For idle measurements, keep the Release build of WindowsChecks available. The script opens and closes copies of the packaged test calendar. Omit `-Populated` to measure a new empty profile.

```powershell
dotnet publish Windows/Daymark.Windows.csproj -c Release -r win-x64 --self-contained true -p:DaymarkRust=true -o artifacts/win-x64-rust
./Build/Measure-Idle.ps1 -Executable artifacts/win-x64-rust/Daymark.exe -OutputPath artifacts/idle-populated.json -Relaunches 3 -Populated
```

Automated Windows checks run a short comparison, test disabled, missing and unusable libraries, and verify packaging, idle CPU and actual module loading. A manual run of **Native Windows checks** adds the complete 0.14 comparisons. Linux checks exercise the portable library directly from Rust, C and .NET. The published preview workflow keeps C# as its default during the transition. Signing and provider performance remain separate release checks.
