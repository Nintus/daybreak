using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text.Json;
using Daymark.Core;

const int samplesPerScenario = 21;
if (args is ["--require-rust"] && !NativeRecurrence.Available)
    throw new InvalidOperationException("The Rust engine was requested but could not be loaded.");
if (args is ["--require-managed"] && NativeRecurrence.Available)
    throw new InvalidOperationException("The managed engine was requested but Rust was loaded.");
if (args.Length > 0 && args is not ["--require-rust"] and not ["--require-managed"])
    throw new ArgumentException("Expected --require-rust, --require-managed or no arguments.");
var zone = CalendarTime.FindZone("America/New_York");
var results = new List<object>();
var first = Fixture.Anchor;
foreach (var size in new[] { 10_000, 100_000 })
{
    var document = Fixture.Mixed(size, first);
    document.Validate();
    if (size == 10_000)
    {
        var folder = Directory.CreateTempSubdirectory("daymark-load-benchmark-");
        try
        {
            var store = new CalendarStore(Path.Combine(folder.FullName, "calendar.json"));
            store.Save(document);
            Measure("load", size, () => store.Load().Events);
        }
        finally { folder.Delete(true); }
    }
    Measure("week", size, () => Recurrence.InRange(document, first, 7, zone).Events);
    Measure("month", size, () => Recurrence.InRange(document, first, 42, zone).Events);
    Measure("search-title", size, () => CalendarSearch.Find(document, "planning review", first, zone));
    Measure("search-miss", size, () => CalendarSearch.Find(document, "no such meeting", first, zone));
    Measure("search-common", size, () => CalendarSearch.Find(document, "quarterly", first, zone));
}
var series = Fixture.Series();
series.Validate();
Measure("counted-series-month", series.Events.Count, () => Recurrence.InRange(series, first, 42, zone).Events);
var zoned = Fixture.Series(CalendarTime.FindZone("America/Chicago"));
zoned.Validate();
Measure("zoned-series-month", zoned.Events.Count, () => Recurrence.InRange(zoned, first, 42, zone).Events);
var later = first.AddYears(10);
Measure("late-series-month", series.Events.Count, () => Recurrence.InRange(series, later, 42, zone).Events);
foreach (var count in new[] { 20, 1_000, 10_000 })
{
    var overlapping = Fixture.Overlapping(count);
    Measure("day-layout", count, () => WeekLayout.TimedDay(overlapping, first));
}
Console.WriteLine(JsonSerializer.Serialize(new
{
    runtime = RuntimeInformation.FrameworkDescription,
    os = RuntimeInformation.OSDescription,
    tieredCompilation = Environment.GetEnvironmentVariable("DOTNET_TieredCompilation") ?? "default",
    engine = NativeRecurrence.Available ? "rust" : "managed",
    architecture = RuntimeInformation.ProcessArchitecture.ToString(),
    samples = samplesPerScenario,
    results
}, new JsonSerializerOptions { WriteIndented = true }));

void Measure<T>(string scenario, int events, Func<IReadOnlyList<T>> action)
{
    var expected = action();
    for (var i = 0; i < 4; i++) action();
    var elapsed = new double[samplesPerScenario];
    var allocations = new long[elapsed.Length];
    for (var i = 0; i < elapsed.Length; i++)
    {
        var bytes = GC.GetAllocatedBytesForCurrentThread();
        var start = Stopwatch.GetTimestamp();
        var actual = action();
        elapsed[i] = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
        allocations[i] = GC.GetAllocatedBytesForCurrentThread() - bytes;
        if (!actual.SequenceEqual(expected)) throw new InvalidOperationException($"Unstable result in {scenario}.");
    }
    Array.Sort(elapsed);
    Array.Sort(allocations);
    results.Add(new
    {
        scenario, events, rows = expected.Count,
        digest = Convert.ToHexString(SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(expected))),
        medianMs = Math.Round(elapsed[elapsed.Length / 2], 3),
        p95Ms = Math.Round(elapsed[(int)Math.Ceiling(elapsed.Length * .95) - 1], 3),
        managedBytes = allocations[allocations.Length / 2]
    });
}
