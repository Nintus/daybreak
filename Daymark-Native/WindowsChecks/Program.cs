using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using Daymark.Core;
using Daymark.Windows;
using Daymark.Migration;
using Daymark.Providers;

internal static class Program
{
    [STAThread]
    private static void Main(string[] args)
    {
        if (args is ["--render-calendars", var destination])
        {
            WindowRenderCheck.Run(destination);
            return;
        }
        if (args is ["--write-test-calendar", var folderPath])
        {
            var path = Path.Combine(Path.GetFullPath(folderPath), "TestCalendar");
            if (Directory.Exists(path)) throw new IOException("This folder already has a test calendar.");
            var store = new CalendarStore(Path.Combine(path, "calendar.json"));
            store.Save(Fixture.Mixed(10_000, DateOnly.FromDateTime(DateTime.Today)));
            if (store.Load().Events.Count != 10_000) throw new InvalidDataException("The test calendar is incomplete.");
            return;
        }
        if (args is ["--benchmark"] or ["--benchmark-reduced-motion"])
        {
            WindowBenchmark.Run(args[0] == "--benchmark-reduced-motion");
            return;
        }
        if (args is ["--require-rust"] && !CalendarEngine.UsingRust)
            throw new InvalidOperationException("The Rust engine was requested but could not be loaded.");
        if (args.Length != 0 && args is not ["--require-rust"]) throw new ArgumentException(
            "Expected --benchmark, --benchmark-reduced-motion, --require-rust, --write-test-calendar <folder>, --render-calendars <folder> or no arguments.");
        var folder = Path.Combine(Path.GetTempPath(), "daymark-wpf-checks-" + Guid.NewGuid()); Directory.CreateDirectory(folder);
        try
        {
            var app = new Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
            NativeTheme.Apply(app, Path.Combine(folder, "appearance.txt")); NativeTheme.Select(AppThemeMode.Dark);
            var changes = 0; NativeTheme.Changed += () => changes++;
            var brush = NativeTheme.Ink;
            for (var i = 0; i < 100; i++) NativeTheme.Refresh();
            Check(changes == 0 && ReferenceEquals(brush, NativeTheme.Ink), "100 identical theme refreshes preserve palette resources without notifications");
            NativeTheme.Select(AppThemeMode.Light);
            Check(changes == 1 && ReferenceEquals(brush, NativeTheme.Ink), "a theme change updates the existing shared palette exactly once");
            foreach (var basis in Enum.GetValues<ThemeBase>())
            foreach (var accent in new[] { "#000000", "#FFFFFF", "#FFFF00", "#FF0000", "#00FF00", "#0000FF", "#7986FF", "#E9A1BE" })
            {
                var palette = ThemePalette.Build(basis, accent);
                if (ThemePalette.Contrast(palette["Accent"], palette["OnAccent"]) < 4.5 || ThemePalette.Contrast(palette["AccentInk"], palette["Soft"]) < 4.5 || ThemePalette.Contrast(palette["Muted"], palette["Surface"]) < 4.5 || ThemePalette.Contrast(palette["Muted"], palette["Background"]) < 4.5) throw new Exception("Unreadable generated palette");
                if (basis == ThemeBase.Oled && (palette["Background"] != System.Windows.Media.Colors.Black || palette["Surface"] != System.Windows.Media.Colors.Black)) throw new Exception("OLED surfaces must be pure black");
            }
            Check(true, "extreme accent colors retain readable generated text and pure black OLED surfaces");
            var preferencePath = Path.Combine(folder, "appearance.txt");
            var previousBytes = File.ReadAllText(preferencePath);
            var previousSettings = NativeTheme.Settings;
            NativeTheme.Preview(new(AppThemeMode.Custom, "#63C4A0", ThemeBase.Oled));
            Check(File.ReadAllText(preferencePath) == previousBytes, "theme previews never persist settings");
            NativeTheme.Preview(previousSettings);
            using (var themes = new WindowLifetime(new ThemeDialog())) { NativeTheme.Preview(new(AppThemeMode.Oled)); }
            Check(NativeTheme.Settings == previousSettings, "closing the theme studio without saving restores the original palette");
            NativeTheme.Save(new(AppThemeMode.Custom, "#E9A1BE", ThemeBase.Dark));
            var stored = System.Text.Json.JsonSerializer.Deserialize<ThemeSettings>(File.ReadAllText(preferencePath));
            Check(stored == NativeTheme.Settings, "custom accent and base persist together");
            NativeTheme.Select(AppThemeMode.Light);
            var store = new CalendarStore(Path.Combine(folder, "calendar.json"));
            var window = new CalendarWindow(store, CalendarDocument.Empty(), true);
            var flags = BindingFlags.Instance | BindingFlags.NonPublic;
            var grid = (Grid)typeof(CalendarWindow).GetField("days", flags)!.GetValue(window)!;
            var cell = grid.Children[7];
            var activate = typeof(Window).GetMethod("OnActivated", flags)!;
            for (var i = 0; i < 100; i++) activate.Invoke(window, [EventArgs.Empty]);
            Check(ReferenceEquals(cell, grid.Children[7]), "100 unchanged activations preserve the existing month visual tree");
            typeof(CalendarWindow).GetField("renderedToday", flags)!.SetValue(window, new DateOnly(2000, 1, 1));
            activate.Invoke(window, [EventArgs.Empty]);
            Check((DateOnly?)typeof(CalendarWindow).GetField("renderedToday", flags)!.GetValue(window) == CalendarTime.Today(TimeZoneInfo.Local)
                && ReferenceEquals(cell, grid.Children[7]), "activation updates today's date without replacing the month cells");
            var selection = typeof(CalendarWindow).GetMethod("SelectDay", flags)!;
            var currentMonth = (DateOnly)typeof(CalendarWindow).GetField("month", flags)!.GetValue(window)!;
            var stableCell = grid.Children[7];
            var nextDay = grid.Children.OfType<MonthDayButton>().First(c => c.Date.Month == currentMonth.Month && c.Date.Day == 15).Date;
            selection.Invoke(window, [nextDay]);
            Check(ReferenceEquals(stableCell, grid.Children[7]) && (DateOnly)typeof(CalendarWindow).GetField("selected", flags)!.GetValue(window)! == nextDay,
                "selecting a day within the month reuses the existing visual tree");
            selection.Invoke(window, [currentMonth.AddMonths(1)]);
            var newFirst = WeekLayout.StartOfWeek(currentMonth.AddMonths(1));
            var updated = grid.Children.OfType<MonthDayButton>().ToArray();
            Check(ReferenceEquals(stableCell, updated[0]) && updated.Length == 42 &&
                updated.Select(c => c.Date).SequenceEqual(Enumerable.Range(0, 42).Select(newFirst.AddDays))
                && System.Windows.Automation.AutomationProperties.GetName(updated[0]).StartsWith(newFirst.ToString("D")),
                "month navigation reuses cells and updates their visible and accessible dates");
            updated[12].RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            Check((DateOnly)typeof(CalendarWindow).GetField("selected", flags)!.GetValue(window)! == newFirst.AddDays(12),
                "a reused month cell selects its current date");
            CheckMonthPreviews();
            CheckTimelineReuse();
            foreach (var animations in new[] { false, true }) foreach (var highContrast in new[] { false, true }) foreach (var reduced in new[] { false, true })
                if (NativeMotion.Allowed(animations, highContrast, reduced) != (animations && !highContrast && !reduced)) throw new Exception("Motion policy failed");
            Check(true, "Windows animation, high contrast and app reduced-motion preferences gate transitions");
            var motionSurface = new Border { Opacity = .75 };
            var motionWindow = new Window { Content = motionSurface, Width = 160, Height = 120, ShowInTaskbar = false };
            motionWindow.Show(); NativeMotion.SetReduced(false);
            var enabled = NativeMotion.Enabled; NativeMotion.Reveal(motionSurface); NativeMotion.Reveal(motionSurface);
            Check(NativeMotion.ActiveCount == (enabled ? 1 : 0), "rapid transitions replace the previous animation without accumulating clocks");
            NativeMotion.SetReduced(true);
            Check(NativeMotion.ActiveCount == 0 && !motionSurface.HasAnimatedProperties && motionSurface.Opacity == .75 && File.ReadAllText(Path.Combine(folder, "motion.txt")) == "reduced",
                "reducing motion immediately removes clocks, preserves opacity and persists the preference");
            NativeMotion.Reveal(motionSurface);
            Check(NativeMotion.ActiveCount == 0 && !motionSurface.HasAnimatedProperties, "reduced motion does not schedule an animation");
            NativeMotion.SetReduced(false); NativeMotion.Reveal(motionSurface);
            var frame = new System.Windows.Threading.DispatcherFrame();
            var deadline = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(350) };
            deadline.Tick += (_, _) => { deadline.Stop(); frame.Continue = false; }; deadline.Start();
            System.Windows.Threading.Dispatcher.PushFrame(frame);
            Check(NativeMotion.ActiveCount == 0 && !motionSurface.HasAnimatedProperties && motionSurface.Opacity == .75,
                "completed transitions release clocks and return to the element's base opacity");
            var unloaded = false;
            motionSurface.Unloaded += (_, _) => unloaded = true;
            NativeMotion.Reveal(motionSurface); motionWindow.Close();
            PumpUntil(() => unloaded);
            Check(NativeMotion.ActiveCount == 0 && !motionSurface.HasAnimatedProperties, "closing an animating surface releases its motion state");
            Check(new System.Windows.Media.Typeface(HorizonBrand.Wordmark, FontStyles.Normal, FontWeights.Normal, FontStretches.Normal).TryGetGlyphTypeface(out var brandFont) && brandFont.FontUri.ToString().Contains("manrope", StringComparison.OrdinalIgnoreCase), "bundled Horizon wordmark font resolves");
            Check(((System.Windows.Media.Imaging.BitmapFrame)HorizonBrand.Icon).PixelWidth > 0 && HorizonBrand.Logo(40) is Viewbox, "Horizon window icon and scalable mark load from app resources");
            var auth = new AccountAuthorization(folder);
            auth.Configure(new("fixture.apps.googleusercontent.com", "synthetic-secret", "11111111-1111-1111-1111-111111111111"));
            Check(new AccountAuthorization(folder).Applications.GoogleClientSecret == "synthetic-secret", "OAuth setup survives a protected-cache round trip");
            Check(!Directory.GetFiles(Path.Combine(folder, "credentials")).Any(p => System.Text.Encoding.UTF8.GetString(File.ReadAllBytes(p)).Contains("synthetic-secret")), "OAuth setup is not written as plaintext");
            var googleStore = new ProtectedAccountFiles(Path.Combine(folder, "google-token-fixture"));
            var token = new Google.Apis.Auth.OAuth2.Responses.TokenResponse { AccessToken = "synthetic-access", RefreshToken = "synthetic-refresh", ExpiresInSeconds = 3600, IssuedUtc = DateTime.UtcNow };
            googleStore.StoreAsync("fixture", token).GetAwaiter().GetResult();
            var restored = googleStore.GetAsync<Google.Apis.Auth.OAuth2.Responses.TokenResponse>("fixture").GetAwaiter().GetResult();
            Check(restored.AccessToken == token.AccessToken && restored.RefreshToken == token.RefreshToken && restored.ExpiresInSeconds == 3600 && restored.IssuedUtc == token.IssuedUtc,
                "Google token material and expiry survive the protected store round trip");
            using var dialog = new WindowLifetime(new AccountsDialog(new AccountService(folder)));
            Check(dialog.Window.Content is DockPanel, "native account manager constructs with an isolated cache");
            var draft = ImportIdentity.Account("Thunderbird", "Work", "fixture@outlook.com", "")!;
            var migrationFolder = Path.Combine(folder, "migration"); Directory.CreateDirectory(migrationFolder);
            var ics = Path.Combine(migrationFolder, "fixture.ics");
            File.WriteAllText(ics, "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:fixture\nSUMMARY:Imported planning\nDTSTART:20261104T090000\nDTEND:20261104T100000\nEND:VEVENT\nEND:VCALENDAR");
            var importedDocument = CalendarDocument.Empty(); var importSaves = 0;
            var appearanceBeforeImport = NativeTheme.Settings;
            var report = new DiscoveryReport([draft], [ics], [new("Thunderbird", "Dark"), new("Fantastical", DefaultDurationMinutes: 45)], ["Synthetic migration preview"]);
            using (var importer = new WindowLifetime(new ImportDialog(migrationFolder, () => importedDocument, next => { importedDocument = next; importSaves++; return true; }, () => report)))
            {
                importer.Window.Show();
                var type = typeof(ImportDialog);
                bool Idle() => importer.Window.IsLoaded && !(bool)type.GetField("busy", flags)!.GetValue(importer.Window)!;
                PumpUntil(Idle);
                var profileRows = (StackPanel)type.GetField("profiles", flags)!.GetValue(importer.Window)!;
                var fileRows = (StackPanel)type.GetField("files", flags)!.GetValue(importer.Window)!;
                var importButton = (Button)type.GetField("apply", flags)!.GetValue(importer.Window)!;
                Check(profileRows.Children.Count == 1 && fileRows.Children.Count == 1 && importSaves == 0 && !File.Exists(Path.Combine(migrationFolder, "imported-accounts.json")), "migration preview lists identities and ICS without persisting them");
                Check(NativeTheme.Settings == appearanceBeforeImport, "discovered appearance never changes the theme before import");
                ((ComboBox)type.GetField("theme", flags)!.GetValue(importer.Window)!).SelectedIndex = 1;
                ((ComboBox)type.GetField("duration", flags)!.GetValue(importer.Window)!).SelectedIndex = 1;
                importer.Window.Dispatcher.Invoke(() => importButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent)));
                PumpUntil(Idle);
                Check(importSaves == 1 && importedDocument.Events.Single().Title == "Imported planning" && new AccountDraftStore(Path.Combine(migrationFolder, "imported-accounts.json")).Read().Single() == draft && NativeTheme.Mode == AppThemeMode.Dark && new EventDefaults(migrationFolder).Minutes == 45, "selected migration persists events, sign-in drafts and compatible settings");
                importer.Window.Dispatcher.Invoke(() => importButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent)));
                PumpUntil(Idle);
                Check(importSaves == 1 && importedDocument.Events.Count == 1, "repeating import does not duplicate events or re-save the calendar");
            }
            var migrationAccountsService = new AccountService(migrationFolder);
            var migratedAccounts = new AccountsDialog(migrationAccountsService);
            migratedAccounts.Render(migrationAccountsService.Overview());
            var accountRows = (StackPanel)typeof(AccountsDialog).GetField("rows", flags)!.GetValue(migratedAccounts)!;
            Check(accountRows.Children.OfType<Border>().Count() == 1, "imported account appears in the account manager before sign-in"); migratedAccounts.Close();
            CheckAccountCoverage(folder, flags);
            using (var editor = new WindowLifetime(new EventEditor(new(2026, 11, 4), null, new(9, 0), defaultDurationMinutes: new EventDefaults(migrationFolder).Minutes)))
            {
                var endField = (TextBox)typeof(EventEditor).GetField("endTime", flags)!.GetValue(editor.Window)!;
                Check(endField.Text == "09:45", "new-event editor uses the imported default duration");
            }
            var phraseDay = new DateOnly(2026, 11, 4);
            var preset = QuickEventParser.Parse("Team review today at 9am for 45m every week remind 27m before", phraseDay, 60, "personal");
            var review = new EventEditor(phraseDay, null, defaultZone: TimeZoneInfo.Utc, preset: preset);
            review.Loaded += (_, _) => review.Dispatcher.InvokeAsync(() =>
            {
                FindButtons(review).Single(button => button.IsDefault).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                if (review.Result is null) review.Close();
            });
            Check(review.ShowDialog() == true && review.Result is { ReminderMinutes: 27, StartUtc: not null } saved &&
                saved.Title == preset.Title && saved.Start == preset.Start && saved.End == preset.End && saved.Recurrence?.Frequency == RecurrenceFrequency.Weekly,
                "reviewing a Quick Add draft uses the native editor and preserves its timing, repeat and custom reminder");

            var reminderFolder = Path.Combine(folder, "reminders"); Directory.CreateDirectory(reminderFolder);
            File.WriteAllText(Path.Combine(reminderFolder, "keep-in-tray.txt"), "");
            var dueUtc = DateTime.UtcNow.AddSeconds(3);
            var dueWall = DateTime.SpecifyKind(dueUtc, DateTimeKind.Unspecified);
            var reminderEvent = CalendarTime.Anchor(new(Guid.NewGuid(), "Test tray reminder", dueWall, dueWall.AddMinutes(30), ReminderMinutes: 0), TimeZoneInfo.Utc);
            var trayWindow = new CalendarWindow(new CalendarStore(Path.Combine(reminderFolder, "calendar.json")), new(3, [reminderEvent]), true);
            var closed = false;
            trayWindow.Closed += (_, _) => closed = true;
            trayWindow.Show();
            PumpUntil(() => trayWindow.IsLoaded);
            trayWindow.Close();
            Check(!trayWindow.IsVisible && !closed, "closing an opted-in calendar hides it to the notification area");
            PumpUntil(() => app.Windows.OfType<ReminderWindow>().Any(popup => popup.IsVisible));
            var reminderWindow = app.Windows.OfType<ReminderWindow>().Single();
            Check(!trayWindow.IsVisible && reminderWindow.IsVisible, "a scheduled reminder window opens while the calendar is hidden");
            FindButtons(reminderWindow).Single(button => (string?)button.Content == "Snooze 5 min").RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var reminderState = new ReminderStateStore(Path.Combine(reminderFolder, ReminderStateStore.FileName)).Load();
            Check(reminderState.Values.Single() > DateTime.UtcNow && !reminderWindow.IsVisible, "snoozing a reminder persists its new deadline and closes the alert");
            typeof(CalendarWindow).GetMethod("QuitDaymark", flags)!.Invoke(trayWindow, null);
            Check(closed && typeof(CalendarWindow).GetField("tray", flags)!.GetValue(trayWindow) is null, "explicit quit closes a hidden calendar and releases its tray icon");
            CheckPlanningWorkflow(folder, flags);
            window.Close(); app.Shutdown();
            Console.WriteLine($"{passed} Windows checks passed");
        }
        finally { Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools(); Directory.Delete(folder, true); }
    }
    private static int passed;
    private static void Check(bool result, string name)
    {
        if (!result) throw new Exception(name);
        passed++;
        Console.WriteLine("PASS " + name);
    }
    private static IEnumerable<Button> FindButtons(DependencyObject root) => FindElements<Button>(root);

    private static IEnumerable<T> FindElements<T>(DependencyObject root) where T : DependencyObject
    {
        if (root is T element) yield return element;
        foreach (var child in LogicalTreeHelper.GetChildren(root).OfType<DependencyObject>())
            foreach (var descendant in FindElements<T>(child)) yield return descendant;
    }

    private static void CheckPlanningWorkflow(string folder, BindingFlags flags)
    {
        var planningFolder = Path.Combine(folder, "planner");
        Directory.CreateDirectory(planningFolder);
        var day = CalendarTime.Today(TimeZoneInfo.Local);
        var start = day.ToDateTime(new TimeOnly(9, 0));
        var work = new CalendarDefinition("work", "Work");
        var workEvent = new CalendarEvent(Guid.NewGuid(), "Work session", start, start.AddHours(1), CalendarId: work.Id);
        var personalEvent = workEvent with { Id = Guid.NewGuid(), Title = "Personal session", CalendarId = "personal" };
        var task = new CalendarTask(Guid.NewGuid(), "Prepare notes", day);
        var snapshot = new CalendarDocument(3, [workEvent, personalEvent], [CalendarDefinition.Personal, work], [task]);
        var settings = new CalendarViewSettingsStore(planningFolder);
        var focus = new CalendarSet(Guid.NewGuid(), "Work focus", [work.Id], work.Id, ShowTasks: false);
        settings.Save(new([focus], [], focus.Id));
        var store = new CalendarStore(Path.Combine(planningFolder, "calendar.json"));
        store.Save(snapshot);
        var planner = new CalendarWindow(store, store.Load(), true);
        planner.Show();
        PumpUntil(() => planner.IsLoaded);
        var type = typeof(CalendarWindow);
        Check(!File.Exists(Path.Combine(planningFolder, "accounts.sqlite")) &&
            type.GetField("accountService", flags)!.GetValue(planner) is null,
            "opening a local calendar leaves the account database uncreated");
        var openCache = (Task<AccountService>)type.GetMethod("OpenAccountCacheAsync", flags)!.Invoke(planner, null)!;
        PumpUntil(() => openCache.IsCompleted);
        Check(openCache.GetAwaiter().GetResult().Read().Count == 0 && File.Exists(Path.Combine(planningFolder, "accounts.sqlite")),
            "first use can initialize a new account cache on demand");
        var views = (Dictionary<CalendarViewMode, RadioButton>)type.GetField("viewButtons", flags)!.GetValue(planner)!;
        var content = (ContentControl)type.GetField("calendarContent", flags)!.GetValue(planner)!;
        views[CalendarViewMode.Agenda].IsChecked = true;
        ListBox AgendaList() => FindElements<ListBox>((DependencyObject)content.Content).Single();
        Check(AgendaList().Items.Count == 2 && (string?)type.GetMethod("DefaultCalendarId", flags)!.Invoke(planner, null) == work.Id,
            "an active calendar set limits Agenda rows and routes new events to its default calendar");
        planner.UpdateLayout();
        var eventRow = (ListBoxItem)AgendaList().ItemContainerGenerator.ContainerFromIndex(1);
        PumpUntil(() => System.Windows.Automation.AutomationProperties.GetName(eventRow).StartsWith("Work session. ", StringComparison.Ordinal));
        var rowTitle = FindVisualElements<TextBlock>(eventRow).Single(label => label.Text == workEvent.Title);
        Check(SystemParameters.HighContrast || (rowTitle.Foreground is System.Windows.Media.SolidColorBrush actual &&
            NativeTheme.Ink is System.Windows.Media.SolidColorBrush expected && actual.Color == expected.Color),
            "Agenda titles use the readable theme ink and screen readers receive concise row names");
        var selector = (ComboBox)type.GetField("calendarSetPicker", flags)!.GetValue(planner)!;
        selector.SelectedIndex = 0;
        Check(AgendaList().Items.Count == 4 && settings.Load().ActiveSetId is null, "switching to all calendars restores events and due tasks in Agenda");

        foreach (var mode in new[] { CalendarViewMode.Week, CalendarViewMode.Day })
        {
            views[mode].IsChecked = true;
            planner.UpdateLayout();
            var timeline = (WeekView)content.Content;
            var appointments = FindButtons(timeline).Where(b => b.Parent is Canvas).OrderBy(Canvas.GetLeft).ToArray();
            Check(appointments.Length == 2 && appointments[0].Parent == appointments[1].Parent &&
                  appointments[0].ActualWidth > 0 && Math.Abs(appointments[0].ActualWidth - appointments[1].ActualWidth) < 1 &&
                  Canvas.GetLeft(appointments[0]) + appointments[0].ActualWidth <= Canvas.GetLeft(appointments[1]) &&
                  appointments.All(b => Canvas.GetTop(b) == 9 * 60 && b.IsVisible),
                $"{mode} view displays simultaneous appointments side by side at the correct hour");
        }
        views[CalendarViewMode.Agenda].IsChecked = true;
        type.GetMethod("MoveEvent", flags)!.Invoke(planner, [workEvent, day.AddDays(1), new TimeOnly(14, 15)]);
        Check(store.Load().Events.Single(item => item.Id == workEvent.Id).Start == day.AddDays(1).ToDateTime(new TimeOnly(14, 15)) &&
            store.Load().TaskList.Single() == task, "the reschedule action saves the new start and preserves task data");
        planner.Close();

        snapshot = store.Load();
        var tasks = new TasksDialog(() => snapshot, (next, _) => { store.Save(next); snapshot = next; return true; }, () => work.Id, day, TimeZoneInfo.Utc, 45);
        tasks.Show();
        PumpUntil(() => tasks.IsLoaded);
        FindElements<ListBox>(tasks).Single().SelectedIndex = 0;
        tasks.Dispatcher.InvokeAsync(() =>
        {
            var editor = Application.Current.Windows.OfType<EventEditor>().Single(window => window.IsVisible);
            FindButtons(editor).Single(button => button.IsDefault).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (editor.Result is null) editor.Close();
        }, System.Windows.Threading.DispatcherPriority.Background);
        FindButtons(tasks).Single(button => Equals(button.Content, "_Schedule time…")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        var linked = store.Load().TaskList.Single();
        Check(linked.ScheduledEventId is { } block && store.Load().Events.Any(item => item.Id == block && item.CalendarId == work.Id && item.End - item.Start == TimeSpan.FromMinutes(45)),
            "scheduling a task uses the event editor and persists a linked time block");
        FindButtons(tasks).Single(button => Equals(button.Content, "_Complete")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Check(store.Load().TaskList.Single().IsCompleted && store.Load().Events.Count == 3, "completing a task keeps its scheduled block on the calendar");
        tasks.Close();
    }

    private static IEnumerable<T> FindVisualElements<T>(DependencyObject root) where T : DependencyObject
    {
        if (root is T element) yield return element;
        for (var index = 0; index < System.Windows.Media.VisualTreeHelper.GetChildrenCount(root); index++)
            foreach (var child in FindVisualElements<T>(System.Windows.Media.VisualTreeHelper.GetChild(root, index))) yield return child;
    }
    private static void CheckMonthPreviews()
    {
        var date = new DateOnly(2026, 11, 4);
        var start = date.ToDateTime(new TimeOnly(9, 0));
        var item = new CalendarEvent(Guid.NewGuid(), "Original title", start, start.AddHours(1));
        var cell = new MonthDayButton(_ => { });
        using var host = new WindowLifetime(new Window { Content = cell, Width = 210, Height = 200, ShowInTaskbar = false });
        cell.Update(date, true, false, true, [item]);
        host.Window.Show();
        host.Window.UpdateLayout();
        var preview = FindElements<TextBlock>(cell).Single(t => t.Text == item.Title);
        cell.Update(date.AddMonths(1), true, false, false, [item with { Title = "Changed title" }]);
        Check(preview.Text == "Changed title" && (string?)preview.ToolTip == "Changed title",
            "month previews refresh their event text and tooltip when reused");
        cell.Update(date.AddMonths(2), true, true, false, []);
        Check(preview.Text == "" && preview.ToolTip is null && !preview.IsVisible &&
            System.Windows.Automation.AutomationProperties.GetName(cell).Contains("0 events"),
            "cleared previews do not expose titles from the previous month");
    }
    private static void CheckTimelineReuse()
    {
        var first = new DateOnly(2026, 11, 2);
        var next = first.AddDays(7);
        CalendarEvent Meeting(DateOnly day, string title, int hour) => new(Guid.NewGuid(), title,
            day.ToDateTime(new TimeOnly(hour, 0)), day.ToDateTime(new TimeOnly(hour + 1, 0)));
        CalendarEvent Holiday(DateOnly day, string title) => new(Guid.NewGuid(), title,
            day.ToDateTime(TimeOnly.MinValue), day.AddDays(1).ToDateTime(TimeOnly.MinValue), AllDay: true);
        var old = Meeting(first, "Old meeting", 8);
        var fresh = Meeting(next, "Fresh meeting", 10);
        var holiday = Holiday(next, "Fresh holiday");
        var opened = new List<CalendarEvent>();
        var chosen = new List<DateOnly>();
        var view = new WeekView(new(3, [old, Holiday(first, "Old holiday")]), first, chosen.Add, opened.Add,
            (_, _) => { }, 360, moveEvent: (_, _, _) => { }, canMove: item => item.Id == old.Id);
        using var host = new WindowLifetime(new Window { Content = view, Width = 850, Height = 580, ShowInTaskbar = false });
        host.Window.Show();
        PumpUntil(() => view.VerticalOffset == 360);
        Button Find(string text) => FindButtons(view).Single(button =>
            System.Windows.Automation.AutomationProperties.GetName(button).StartsWith(text, StringComparison.Ordinal));
        var timed = Find("Old meeting");
        var allDay = Find("Old holiday");
        var heading = Find($"Select {first:D}");
        view.Update(new(3, [fresh, holiday]), next, first);
        host.Window.UpdateLayout();
        Check(view.First == next && ReferenceEquals(timed, Find("Fresh meeting")) &&
              ReferenceEquals(allDay, Find("Fresh holiday")) && ReferenceEquals(heading, Find($"Select {next:D}")) &&
              Canvas.GetTop(timed) == 600 && view.VerticalOffset == 360 &&
              timed.ToolTip is string tip && tip.StartsWith("Fresh meeting", StringComparison.Ordinal),
            "timeline paging preserves scroll and refreshes timed and all-day accessibility, labels and positions");
        foreach (var button in new[] { timed, allDay, heading }) button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        Check(opened.SequenceEqual([fresh, holiday]) && chosen.SequenceEqual([next]),
            "reused timeline buttons open only the current event and date");
        var together = new[] { fresh, Meeting(next, "Pairing", 10), Meeting(next, "Design", 10),
            Meeting(next, "📌 Planning", 10) };
        view.Update(new(3, [.. together]), next, first);
        host.Window.UpdateLayout();
        var pin = Find("📌 Planning");
        var labels = FindElements<TextBlock>(pin).ToArray();
        Check(pin.Width < 42 && labels[0].Text == "📌" && labels[1].Visibility == Visibility.Collapsed &&
            pin.ToolTip is string details && details.Contains("📌 Planning"),
            "narrow overlaps keep the first complete character and expose full details");
        var shortItem = fresh with { End = fresh.Start.AddMinutes(5) };
        view.Update(new(3, [shortItem]), next, first);
        host.Window.UpdateLayout();
        labels = FindElements<TextBlock>(Find("Fresh meeting")).ToArray();
        Check(labels[0].Text == fresh.Title && labels[1].Visibility == Visibility.Collapsed,
            "a reused short slot restores its full title without clipping another time line");
        view.Update(new(3, [fresh]), next, first);
        host.Window.UpdateLayout();
        labels = FindElements<TextBlock>(Find("Fresh meeting")).ToArray();
        Check(labels[1].Visibility == Visibility.Visible && labels[1].Text == "10:00",
            "a regular week slot restores its start time after a dense overlap");
        view.Update(CalendarDocument.Empty(), next, first);
        host.Window.UpdateLayout();
        Check(timed.Parent is null && allDay.Parent is null && !FindButtons(view).Any(b => b.Parent is Canvas),
            "an empty page removes old appointments from the timeline");
    }
    private static void CheckAccountCoverage(string folder, BindingFlags flags)
    {
        var accountFolder = Path.Combine(folder, "coverage");
        var cache = new ProviderCache(Path.Combine(accountFolder, "accounts.sqlite"));
        var downloaded = new RemoteCalendar("work", "Work calendar", true);
        var newCalendar = new RemoteCalendar("extra", "Extra calendar", false);
        var account = new ConnectedAccount(Guid.NewGuid(), CalendarProviderKind.Google, "Coverage fixture", "fixture-client",
            SelectedCalendars: [downloaded.Id]);
        var second = new ConnectedAccount(Guid.NewGuid(), CalendarProviderKind.Microsoft, "Second fixture", "fixture-client");
        var timestamp = new DateTime(2026, 11, 11, 15, 42, 0, DateTimeKind.Utc);
        cache.Commit(account, [downloaded, newCalendar], [new(account, downloaded, timestamp.Date, timestamp.Date.AddDays(7), [], timestamp)]);
        cache.SaveDiscovery(second, []);
        var cachedWindow = new CalendarWindow(new CalendarStore(Path.Combine(accountFolder, "calendar.json")), CalendarDocument.Empty(), true);
        cachedWindow.Show();
        var startup = typeof(CalendarWindow).GetField("accountStartup", flags)!;
        PumpUntil(() => startup.GetValue(cachedWindow) is Task { IsCompleted: true });
        Check(((IReadOnlyList<CachedCalendar>)typeof(CalendarWindow).GetField("providerCalendars", flags)!.GetValue(cachedWindow)!).Count == 1,
            "startup still restores an existing connected calendar without opening Accounts");
        cachedWindow.Close();
        var service = new AccountService(accountFolder);
        var dialog = new AccountsDialog(service);
        using var lifetime = new WindowLifetime(dialog);
        var rows = (StackPanel)typeof(AccountsDialog).GetField("rows", flags)!.GetValue(dialog)!;
        StackPanel Section(int index) => (StackPanel)rows.Children.OfType<Border>().ElementAt(index).Child;
        dialog.Render(service.Overview());
        var toggles = Section(0).Children.OfType<CheckBox>().ToArray();
        var details = System.Windows.Automation.AutomationProperties.GetHelpText(toggles[0]);
        Check(toggles[0].IsChecked == true && details.Contains("0 events cached") && details.Contains("UTC")
            && System.Windows.Automation.AutomationProperties.GetHelpText(toggles[1]) == "No offline download",
            "account manager exposes dated coverage for empty downloads and identifies calendars without downloads");
        toggles[1].IsChecked = true;
        toggles[1].RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        try
        {
            service.RefreshAsync(account, Enumerable.Range(0, 51).Select(i => i.ToString()).ToArray(),
                CancellationToken.None, new Progress<AccountRefreshProgress>()).GetAwaiter().GetResult();
            throw new Exception("Expected the invalid selection to fail.");
        }
        catch (InvalidDataException) { }
        dialog.Render(service.Overview());
        Check(Section(0).Children.OfType<CheckBox>().Last().IsChecked == true
            && Section(0).Children.OfType<TextBlock>().Any(t => t.Text.Contains("Refresh did not finish") && t.Text.Contains("Previously downloaded"))
            && !Section(1).Children.OfType<TextBlock>().Any(t => t.Text.Contains("Refresh did not finish"))
            && cache.ReadCoverage().Single().RetrievedUtc == timestamp,
            "a failed refresh keeps prior coverage and pending choices, with feedback on the affected account only");
    }
    private static void PumpUntil(Func<bool> done)
    {
        var frame = new System.Windows.Threading.DispatcherFrame(); var expiry = DateTime.UtcNow.AddSeconds(10);
        var timer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(10) };
        timer.Tick += (_, _) => { if (done() || DateTime.UtcNow > expiry) { timer.Stop(); frame.Continue = false; } }; timer.Start();
        System.Windows.Threading.Dispatcher.PushFrame(frame); if (!done()) throw new Exception("Windows operation timed out");
    }
    private sealed class WindowLifetime(Window window) : IDisposable { public Window Window => window; public void Dispose() => window.Close(); }
}
