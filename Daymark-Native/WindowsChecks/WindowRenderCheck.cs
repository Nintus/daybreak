using System.IO;
using System.Security.Cryptography;
using System.Text.Json;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Daymark.Core;
using Daymark.Windows;

// Render only synthetic content. Capturing the WPF root excludes the desktop,
// other windows, the operating system title bar and user profile information.
internal static class WindowRenderCheck
{
    internal static void Run(string destination)
    {
        var output = Directory.CreateDirectory(destination);
        var profile = Directory.CreateTempSubdirectory("daymark-render-");
        try
        {
            var date = DateOnly.FromDateTime(DateTime.Today);
            var store = new CalendarStore(Path.Combine(profile.FullName, "calendar.json"));
            store.Save(Fixture.Mixed(10_000, date));
            File.WriteAllText(Path.Combine(profile.FullName, "motion.txt"), "reduced");
            var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
            NativeTheme.Apply(app, Path.Combine(profile.FullName, "appearance.txt"));
            NativeTheme.Select(AppThemeMode.Light);
            var window = new CalendarWindow(store, store.Load(), testCalendar: true)
            {
                ShowInTaskbar = false, ShowActivated = false,
                WindowStartupLocation = WindowStartupLocation.Manual,
                Left = SystemParameters.VirtualScreenLeft - 1600, Top = SystemParameters.VirtualScreenTop
            };
            window.Show();
            var root = (FrameworkElement)window.Content;
            var hashes = new Dictionary<string, string>();
            void Drain() => window.Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle,
                CancellationToken.None, TimeSpan.FromSeconds(30));
            Drain();
            T Named<T>(string name) where T : FrameworkElement =>
                WindowBenchmark.Descendants(root).OfType<T>().Single(e => AutomationProperties.GetName(e) == name);
            var next = Named<Button>("Next period");
            var previous = Named<Button>("Previous period");
            void Save(string name)
            {
                Drain();
                root.UpdateLayout();
                var w = (int)Math.Ceiling(root.ActualWidth + root.Margin.Left + root.Margin.Right);
                var h = (int)Math.Ceiling(root.ActualHeight + root.Margin.Top + root.Margin.Bottom);
                if (w < 700 || h < 450 || NativeMotion.Enabled)
                    throw new InvalidOperationException("Expected a visible, settled calendar.");
                var frame = new RenderTargetBitmap(w, h, 96, 96, PixelFormats.Pbgra32);
                var background = new DrawingVisual();
                using (var context = background.RenderOpen())
                    context.DrawRectangle(window.Background, null, new Rect(0, 0, w, h));
                frame.Render(background);
                frame.Render(root);
                var bytes = new byte[w * h * 4];
                frame.CopyPixels(bytes, w * 4, 0);
                hashes.Add(name, Convert.ToHexString(SHA256.HashData(bytes)));
                var png = new PngBitmapEncoder();
                png.Frames.Add(BitmapFrame.Create(frame));
                using var file = new FileStream(Path.Combine(output.FullName, name + ".png"), FileMode.CreateNew);
                png.Save(file);
            }
            Save("month");
            next.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Save("month-next");
            previous.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Drain();
            NativeTheme.Select(AppThemeMode.Dark);
            Named<RadioButton>("Week view").IsChecked = true;
            Save("week");
            next.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Save("week-next");
            previous.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Drain();
            Named<RadioButton>("Day view").IsChecked = true;
            Save("day");
            NativeTheme.Select(AppThemeMode.Oled);
            Named<RadioButton>("Agenda view").IsChecked = true;
            Save("agenda");
            window.Width = window.MinWidth;
            window.Height = window.MinHeight;
            Named<RadioButton>("Week view").IsChecked = true;
            Save("week-compact");
            if (hashes.Values.Distinct().Count() != hashes.Count)
                throw new InvalidOperationException("Calendar rendering returned duplicate frames for distinct views.");
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                engine = CalendarEngine.UsingRust ? "rust" : "managed", date, hashes
            }));
            window.Close();
            app.Shutdown();
        }
        finally
        {
            Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools();
            profile.Delete(true);
        }
    }
}
