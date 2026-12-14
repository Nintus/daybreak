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
    internal static void Run(bool reducedMotion)
    {
        var folder = Directory.CreateTempSubdirectory("daymark-window-benchmark-");
        try
        {
            var store = new CalendarStore(Path.Combine(folder.FullName, "calendar.json"));
            var anchor = DateOnly.FromDateTime(DateTime.Today);
            store.Save(Fixture.Mixed(10_000, anchor));
            if (reducedMotion) File.WriteAllText(Path.Combine(folder.FullName, "motion.txt"), "reduced");
            var watch = Stopwatch.StartNew();
            ZoneChoice.Preload();
            var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
            NativeTheme.Apply(app, Path.Combine(folder.FullName, "appearance.txt"));
            var theme = watch.Elapsed.TotalMilliseconds;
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
            var constructed = watch.Elapsed.TotalMilliseconds;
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
            var updates = new List<double>();
            var pauses = new List<object>();
            for (var i = 0; i < 24; i++)
            {
                var before = Cells().First().Date;
                var button = i % 2 == 0 ? next : previous;
                var collections = GC.CollectionCount(0);
                var start = Stopwatch.GetTimestamp();
                button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                var update = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
                DrainDispatcher();
                var elapsed = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
                if (Cells().Count() != 42 || Cells().First().Date == before)
                    throw new InvalidOperationException("The month navigation did not update the calendar.");
                if (i < 3) continue;
                times.Add(elapsed);
                updates.Add(update);
                if (elapsed > 100)
                    pauses.Add(new { step = i - 2, updateMs = Math.Round(update, 2),
                        totalMs = Math.Round(elapsed, 2), gen0 = GC.CollectionCount(0) - collections });
            }
            times.Sort();
            updates.Sort();
            using var process = Process.GetCurrentProcess();
            var monthPrivate = process.PrivateMemorySize64;
            var monthWorkingSet = process.WorkingSet64;
            var otherViews = new List<object>();
            foreach (var mode in new[] { CalendarViewMode.Week, CalendarViewMode.Day, CalendarViewMode.Agenda })
            {
                var button = Descendants(window).OfType<RadioButton>().Single(b => AutomationProperties.GetName(b) == $"{mode} view");
                var changing = Stopwatch.GetTimestamp();
                button.IsChecked = true;
                DrainDispatcher();
                var switchMs = Stopwatch.GetElapsedTime(changing).TotalMilliseconds;
                var page = GetView(window, mode);
                var measures = new List<double>();
                for (var i = 0; i < 12; i++)
                {
                    var action = i % 2 == 0 ? next : previous;
                    var before = (page as WeekView)?.First;
                    var start = Stopwatch.GetTimestamp();
                    action.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    DrainDispatcher();
                    var elapsed = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
                    var updated = GetView(window, mode);
                    if (updated is WeekView timeline ? timeline.First == before : ReferenceEquals(page, updated))
                        throw new InvalidOperationException($"The {mode} page did not change.");
                    page = updated;
                    if (i >= 3) measures.Add(elapsed);
                }
                measures.Sort();
                otherViews.Add(new { mode = mode.ToString(), switchMs = Math.Round(switchMs, 2),
                    medianLayoutMs = Math.Round(measures[measures.Count / 2], 2), maxLayoutMs = Math.Round(measures[^1], 2) });
            }
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                events = document.Events.Count, anchor, animations = NativeMotion.Enabled,
                engine = CalendarEngine.UsingRust ? "rust" : "managed",
                themeMs = Math.Round(theme, 2),
                loadMs = Math.Round(load - theme, 2),
                constructMs = Math.Round(constructed - load, 2),
                renderMs = Math.Round(firstRender - constructed, 2),
                appAndLoadMs = Math.Round(load, 2),
                firstContentRenderedMs = Math.Round(firstRender, 2),
                medianMonthUpdateMs = Math.Round(updates[updates.Count / 2], 2),
                medianMonthLayoutMs = Math.Round(times[times.Count / 2], 2),
                p95MonthLayoutMs = Math.Round(times[(int)Math.Ceiling(times.Count * .95) - 1], 2),
                pauses,
                privateMiB = Math.Round(monthPrivate / 1048576.0, 2),
                workingSetMiB = Math.Round(monthWorkingSet / 1048576.0, 2),
                otherViews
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

    private static FrameworkElement GetView(Window window, CalendarViewMode mode) =>
        Descendants(window).OfType<FrameworkElement>().Single(element =>
            mode == CalendarViewMode.Agenda ? element is AgendaView : element is WeekView);

    private static void DrainDispatcher() =>
        Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle, CancellationToken.None, TimeSpan.FromSeconds(30));

    private static IEnumerable<DependencyObject> Descendants(DependencyObject root)
    {
        yield return root;
        foreach (var child in LogicalTreeHelper.GetChildren(root).OfType<DependencyObject>())
            foreach (var item in Descendants(child)) yield return item;
    }
}
