using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json;
using Daymark.Core;

if (args is ["--require-rust"] && !NativeRecurrence.Available)
    throw new InvalidOperationException("The Rust engine was requested but could not be loaded.");
if (args.Length > 0 && args is not ["--require-rust"]) throw new ArgumentException("Expected --require-rust or no arguments.");
var zone = CalendarTime.FindZone("America/New_York");
var results = new List<object>();
var first = Fixture.Anchor;
foreach (var size in new[] { 10_000, 100_000 })
{
    var document = Fixture.Mixed(size, first);
    document.Validate();
    Measure("week", size, () => Recurrence.InRange(document, first, 7, zone).Events.Count);
    Measure("month", size, () => Recurrence.InRange(document, first, 42, zone).Events.Count);
    Measure("search-title", size, () => CalendarSearch.Find(document, "planning review", first, zone).Count);
    Measure("search-miss", size, () => CalendarSearch.Find(document, "no such meeting", first, zone).Count);
    Measure("search-common", size, () => CalendarSearch.Find(document, "quarterly", first, zone).Count);
}
var series = Fixture.Series();
series.Validate();
Measure("counted-series-month", series.Events.Count, () => Recurrence.InRange(series, first, 42, zone).Events.Count);
Console.WriteLine(JsonSerializer.Serialize(new
{
    runtime = RuntimeInformation.FrameworkDescription,
    engine = NativeRecurrence.Available ? "rust" : "managed",
    architecture = RuntimeInformation.ProcessArchitecture.ToString(),
    samples = 21,
    results
}, new JsonSerializerOptions { WriteIndented = true }));

void Measure(string scenario, int events, Func<int> action)
{
    var expected = action();
    for (var i = 0; i < 4; i++) action();
    var elapsed = new double[21];
    var allocations = new long[elapsed.Length];
    for (var i = 0; i < elapsed.Length; i++)
    {
        var bytes = GC.GetAllocatedBytesForCurrentThread();
        var start = Stopwatch.GetTimestamp();
        var count = action();
        elapsed[i] = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
        allocations[i] = GC.GetAllocatedBytesForCurrentThread() - bytes;
        if (count != expected) throw new InvalidOperationException($"Unstable result in {scenario}.");
    }
    Array.Sort(elapsed);
    Array.Sort(allocations);
    results.Add(new
    {
        scenario, events, rows = expected,
        medianMs = Math.Round(elapsed[elapsed.Length / 2], 3),
        p95Ms = Math.Round(elapsed[(int)Math.Ceiling(elapsed.Length * .95) - 1], 3),
        managedBytes = allocations[allocations.Length / 2]
    });
}
