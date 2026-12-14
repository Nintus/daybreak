using System.Diagnostics;
using System.IO;
using System.Text.Json;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Threading;
using Daymark.Core;
using Daymark.Windows;

internal static class WindowBenchmark
{
    internal static void Run()
    {
        var folder = Directory.CreateTempSubdirectory("daymark-window-benchmark-");
        try
        {
            var store = new CalendarStore(Path.Combine(folder.FullName, "calendar.json"));
            var anchor = DateOnly.FromDateTime(DateTime.Today);
            store.Save(Fixture.Mixed(10_000, anchor));
            var watch = Stopwatch.StartNew();
            var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
            NativeTheme.Apply(app, Path.Combine(folder.FullName, "appearance.txt"));
            var document = store.Load();
            var load = watch.Elapsed.TotalMilliseconds;
            var window = new CalendarWindow(store, document, testCalendar: true)
            {
                ShowInTaskbar = false,
                ShowActivated = false,
                WindowStartupLocation = WindowStartupLocation.Manual,
                Left = SystemParameters.VirtualScreenLeft - 1600,
                Top = SystemParameters.VirtualScreenTop
            };
            var firstRender = 0.0;
            window.ContentRendered += (_, _) =>
            {
                if (firstRender == 0) firstRender = watch.Elapsed.TotalMilliseconds;
            };
            window.Show();
            DrainDispatcher();
            if (firstRender == 0 || !window.IsLoaded || Cells().Count() != 42)
                throw new InvalidOperationException("The benchmark calendar did not render.");
            var buttons = Descendants(window).OfType<Button>().ToArray();
            var next = buttons.Single(b => AutomationProperties.GetName(b) == "Next period");
            var previous = buttons.Single(b => AutomationProperties.GetName(b) == "Previous period");
            var times = new List<double>();
            for (var i = 0; i < 24; i++)
            {
                var before = Cells().First().Date;
                var button = i % 2 == 0 ? next : previous;
                var start = Stopwatch.GetTimestamp();
                button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                DrainDispatcher();
                var elapsed = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
                if (Cells().Count() != 42 || Cells().First().Date == before)
                    throw new InvalidOperationException("The month navigation did not update the calendar.");
                if (i >= 3) times.Add(elapsed);
            }
            times.Sort();
            using var process = Process.GetCurrentProcess();
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                events = document.Events.Count, anchor,
                engine = NativeRecurrence.Available ? "rust" : "managed",
                appAndLoadMs = Math.Round(load, 2),
                firstContentRenderedMs = Math.Round(firstRender, 2),
                medianMonthLayoutMs = Math.Round(times[times.Count / 2], 2),
                p95MonthLayoutMs = Math.Round(times[(int)Math.Ceiling(times.Count * .95) - 1], 2),
                privateMiB = Math.Round(process.PrivateMemorySize64 / 1048576.0, 2),
                workingSetMiB = Math.Round(process.WorkingSet64 / 1048576.0, 2)
            }));
            window.Close();
            app.Shutdown();

            IEnumerable<MonthDayButton> Cells() => Descendants(window).OfType<MonthDayButton>();
        }
        finally
        {
            Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools();
            folder.Delete(true);
        }
    }

    private static void DrainDispatcher() =>
        Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle, CancellationToken.None, TimeSpan.FromSeconds(30));

    private static IEnumerable<DependencyObject> Descendants(DependencyObject root)
    {
        yield return root;
        foreach (var child in LogicalTreeHelper.GetChildren(root).OfType<DependencyObject>())
            foreach (var item in Descendants(child)) yield return item;
    }
}
