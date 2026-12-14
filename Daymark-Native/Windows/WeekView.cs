using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Daymark.Core;

namespace Daymark.Windows;

public sealed class WeekView : UserControl
{
    public double VerticalOffset => timeline.VerticalOffset;
    internal bool SingleDay => columns.Length == 1;
    internal DateOnly First => columns[0].Date;
    private readonly ScrollViewer timeline;
    private readonly DayColumn[] columns;
    private readonly Action<CalendarEvent> edit;
    private readonly Func<CalendarEvent, bool>? canMove;
    private const string MoveFormat = "Daymark.TimelineMove";
    private sealed record MoveDrag(CalendarEvent Event, double OffsetMinutes);
    private MoveDrag? dragging;
    private Border? activeMarker;

    private sealed class HourCanvas : Canvas
    {
        private readonly Pen divider = new(NativeTheme.Line, 1);
        protected override void OnRender(DrawingContext context)
        {
            base.OnRender(context);
            for (var hour = 0; hour < 24; hour++)
                context.DrawLine(divider, new(0, hour * 60), new(ActualWidth, hour * 60));
        }
    }

    private sealed class DayColumn
    {
        public DateOnly Date;
        public readonly Button Heading = new() { Content = new TextBlock { TextAlignment = TextAlignment.Center, FontSize = 12 },
            Style = NativeTheme.Style("CalendarDay"), Padding = new Thickness(4, 8, 4, 8),
            BorderBrush = NativeTheme.Line, BorderThickness = new Thickness(0, 0, 1, 1) };
        public readonly StackPanel AllDay = new();
        public readonly HourCanvas Canvas = new() { Height = 1440, ClipToBounds = true };
        public readonly List<AppointmentButton> Timed = [];

        public void Position()
        {
            foreach (var button in Timed)
            {
                var slot = button.Slot!;
                button.SetSlotWidth(Math.Max(1, Canvas.ActualWidth / slot.ColumnCount - 5));
                System.Windows.Controls.Canvas.SetLeft(button, 2 + slot.Column * Canvas.ActualWidth / slot.ColumnCount);
            }
        }
    }

    public WeekView(CalendarDocument document, DateOnly selected, Action<DateOnly> selectDay,
        Action<CalendarEvent> editEvent, Action<DateOnly, TimeOnly> createEvent, double offset, bool singleDay = false, DateOnly? today = null,
        Action<CalendarEvent, DateOnly, TimeOnly>? moveEvent = null, Func<CalendarEvent, bool>? canMove = null)
    {
        edit = editEvent;
        this.canMove = moveEvent is null ? null : canMove;
        var dayCount = singleDay ? 1 : 7;
        columns = new DayColumn[dayCount];
        var minimumWidth = singleDay ? 240 : 640;
        var root = new DockPanel { MinWidth = minimumWidth, Width = minimumWidth };
        var outer = new ScrollViewer { Content = root, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled };
        outer.SizeChanged += (_, e) => root.Width = Math.Max(minimumWidth, e.NewSize.Width);
        Content = outer;
        var header = Columns(dayCount);
        header.Margin = new Thickness(0, 0, SystemParameters.VerticalScrollBarWidth, 0);
        DockPanel.SetDock(header, Dock.Top); root.Children.Add(header);
        Add(header, new TextBlock { Text = "All day", FontSize = 10, Foreground = NativeTheme.Muted, Margin = new Thickness(2, 47, 0, 0) }, 0);
        var grid = Columns(dayCount);
        timeline = new ScrollViewer { Content = grid, VerticalScrollBarVisibility = ScrollBarVisibility.Visible,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
        root.Children.Add(timeline);
        var hours = new Canvas { Height = 1440 };
        for (var hour = 0; hour < 24; hour++)
        {
            var label = new TextBlock { Text = $"{hour:00}:00", FontSize = 10, Foreground = NativeTheme.Muted };
            Canvas.SetTop(label, hour * 60); hours.Children.Add(label);
        }
        Add(grid, hours, 0);
        for (var i = 0; i < dayCount; i++)
        {
            // Callbacks read the current date and event, even after paging.
            var day = columns[i] = new DayColumn();
            var stack = new StackPanel();
            day.Heading.Click += (_, _) => selectDay(day.Date);
            stack.Children.Add(day.Heading);
            stack.Children.Add(new ScrollViewer { Content = day.AllDay, MaxHeight = 100, VerticalScrollBarVisibility = ScrollBarVisibility.Auto });
            Add(header, stack, i + 1);
            var canvas = day.Canvas;
            canvas.SizeChanged += (_, _) => day.Position();
            if (moveEvent is not null) EnableDrop(day, moveEvent);
            canvas.MouseLeftButtonDown += (_, e) =>
            {
                if (e.ClickCount != 2 || e.OriginalSource != canvas) return;
                var minute = Math.Clamp((int)(e.GetPosition(canvas).Y / 30) * 30, 0, 1410);
                createEvent(day.Date, new TimeOnly(minute / 60, minute % 60)); e.Handled = true;
            };
            Add(grid, new Border { Child = canvas, BorderBrush = NativeTheme.Line, BorderThickness = new Thickness(0, 0, 1, 0) }, i + 1);
        }
        Update(document, selected, today ?? DateOnly.FromDateTime(DateTime.Today));
        Loaded += (_, _) => timeline.ScrollToVerticalOffset(offset);
    }

    internal void Update(CalendarDocument document, DateOnly selected, DateOnly today)
    {
        dragging = null;
        if (activeMarker is not null) activeMarker.Visibility = Visibility.Collapsed;
        var first = SingleDay ? selected : WeekLayout.StartOfWeek(selected);
        var events = document.Days(first, columns.Length);
        for (var i = 0; i < columns.Length; i++)
        {
            var day = columns[i];
            var date = first.AddDays(i);
            if (day.Date != date && day.AllDay.Parent is ScrollViewer viewer) viewer.ScrollToTop();
            day.Date = date;
            ((TextBlock)day.Heading.Content).Text = date.ToString("ddd\nMMM d");
            day.Heading.Foreground = date == selected ? NativeTheme.AccentInk : NativeTheme.Muted;
            day.Heading.Background = date == selected ? NativeTheme.Soft : NativeTheme.Surface;
            day.Heading.FontWeight = date == today ? FontWeights.Bold : FontWeights.Normal;
            System.Windows.Automation.AutomationProperties.SetName(day.Heading, $"Select {date:D}");
            day.Canvas.Background = date == selected ? NativeTheme.Subtle : NativeTheme.Surface;

            var allDayCount = 0;
            foreach (var item in events[i].Where(e => e.AllDay))
            {
                if (day.AllDay.Children.Count <= allDayCount)
                    day.AllDay.Children.Add(new AppointmentButton(edit, true));
                ((AppointmentButton)day.AllDay.Children[allDayCount++]).Update(item, null);
            }
            if (day.AllDay.Children.Count > allDayCount)
                day.AllDay.Children.RemoveRange(allDayCount, day.AllDay.Children.Count - allDayCount);

            var slots = WeekLayout.TimedDay(events[i], date);
            for (var j = 0; j < slots.Count; j++)
            {
                if (day.Timed.Count <= j)
                {
                    var button = new AppointmentButton(edit, false);
                    if (canMove is not null) EnableDrag(button, day);
                    day.Timed.Add(button);
                    day.Canvas.Children.Add(button);
                }
                day.Timed[j].Update(slots[j].Event, slots[j]);
            }
            if (day.Timed.Count > slots.Count)
            {
                var remove = day.Timed.Count - slots.Count;
                // Timed buttons always follow the optional drop marker.
                day.Canvas.Children.RemoveRange(day.Canvas.Children.Count - remove, remove);
                day.Timed.RemoveRange(slots.Count, remove);
            }
            day.Position();
        }
    }

    private void EnableDrag(AppointmentButton button, DayColumn day)
    {
        button.PreviewMouseLeftButtonDown += (_, args) =>
            button.Pressed = canMove!(button.Slot!.Event) ? args.GetPosition(button) : null;
        button.PreviewMouseLeftButtonUp += (_, _) => button.Pressed = null;
        button.LostMouseCapture += (_, _) => button.Pressed = null;
        button.PreviewMouseMove += (_, args) =>
        {
            if (button.Pressed is not { } start || args.LeftButton != MouseButtonState.Pressed || dragging is not null) return;
            var cursor = args.GetPosition(button);
            if (Math.Abs(cursor.X - start.X) < SystemParameters.MinimumHorizontalDragDistance &&
                Math.Abs(cursor.Y - start.Y) < SystemParameters.MinimumVerticalDragDistance) return;
            button.Pressed = null;
            args.Handled = true;
            var slot = button.Slot!;
            var clippedMinutes = Math.Max(0, (day.Date.ToDateTime(TimeOnly.MinValue) - slot.Event.Start).TotalMinutes);
            var withinEvent = Math.Clamp(start.Y, 0, Math.Max(0, slot.EndMinute - slot.StartMinute));
            dragging = new(slot.Event, clippedMinutes + withinEvent);
            button.ReleaseMouseCapture();
            try { DragDrop.DoDragDrop(button, new DataObject(MoveFormat, "move", false), DragDropEffects.Move); }
            finally
            {
                dragging = null;
                if (activeMarker is not null) activeMarker.Visibility = Visibility.Collapsed;
                activeMarker = null;
            }
        };
    }

    private void EnableDrop(DayColumn day, Action<CalendarEvent, DateOnly, TimeOnly> moveEvent)
    {
        var canvas = day.Canvas;
        canvas.AllowDrop = true;
        var caption = new TextBlock { Foreground = NativeTheme.OnAccent, FontSize = 11, FontWeight = FontWeights.SemiBold };
        var marker = new Border
        {
            Child = caption, Background = NativeTheme.Accent, Padding = new Thickness(4, 1, 4, 1),
            CornerRadius = new CornerRadius(3), IsHitTestVisible = false, Visibility = Visibility.Collapsed
        };
        Canvas.SetLeft(marker, 2);
        Panel.SetZIndex(marker, 10);
        canvas.Children.Add(marker);

        bool Accepts(DragEventArgs args) => dragging is not null && args.Data.GetDataPresent(MoveFormat, false);
        int Minute(DragEventArgs args) => WeekLayout.SnapMoveMinute(args.GetPosition(canvas).Y - dragging!.OffsetMinutes);
        canvas.DragOver += (_, args) =>
        {
            args.Handled = true;
            args.Effects = Accepts(args) ? DragDropEffects.Move : DragDropEffects.None;
            if (args.Effects == DragDropEffects.None) return;
            var y = args.GetPosition(timeline).Y;
            if (y < 22) timeline.ScrollToVerticalOffset(timeline.VerticalOffset - 15);
            else if (y > timeline.ActualHeight - 22) timeline.ScrollToVerticalOffset(timeline.VerticalOffset + 15);
            var minute = Minute(args);
            caption.Text = TimeOnly.FromTimeSpan(TimeSpan.FromMinutes(minute)).ToString("t");
            Canvas.SetTop(marker, minute);
            if (activeMarker != marker && activeMarker is not null) activeMarker.Visibility = Visibility.Collapsed;
            activeMarker = marker;
            marker.Visibility = Visibility.Visible;
        };
        canvas.DragLeave += (_, _) => marker.Visibility = Visibility.Collapsed;
        canvas.Drop += (_, args) =>
        {
            marker.Visibility = Visibility.Collapsed;
            args.Handled = true;
            if (!Accepts(args)) { args.Effects = DragDropEffects.None; return; }
            var item = dragging!.Event;
            var date = day.Date;
            var time = TimeOnly.FromTimeSpan(TimeSpan.FromMinutes(Minute(args)));
            args.Effects = DragDropEffects.Move;
            Dispatcher.InvokeAsync(() => moveEvent(item, date, time), DispatcherPriority.Background);
        };
    }

    private static Grid Columns(int dayCount)
    {
        var grid = new Grid(); grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(50) });
        for (var i = 0; i < dayCount; i++) grid.ColumnDefinitions.Add(new ColumnDefinition());
        return grid;
    }
    private static void Add(Grid grid, UIElement element, int column) { Grid.SetColumn(element, column); grid.Children.Add(element); }
    private sealed class AppointmentButton : Button
    {
        private readonly TextBlock title = new() { TextTrimming = TextTrimming.CharacterEllipsis,
            FontWeight = FontWeights.SemiBold, FontSize = 12 };
        private readonly TextBlock? time;
        private CalendarEvent? current;
        public WeekSlot? Slot { get; private set; }
        public Point? Pressed { get; set; }

        public AppointmentButton(Action<CalendarEvent> edit, bool allDay)
        {
            Style = NativeTheme.Style("CalendarEvent");
            ToolTipService.SetInitialShowDelay(this, 220);
            ClipToBounds = true;
            HorizontalContentAlignment = HorizontalAlignment.Stretch;
            VerticalContentAlignment = VerticalAlignment.Top;
            Background = allDay ? NativeTheme.TealSoft : NativeTheme.Soft;
            var content = new StackPanel();
            content.Children.Add(title);
            if (!allDay)
            {
                time = new TextBlock { FontSize = 10, Margin = new Thickness(0, 3, 0, 0), TextTrimming = TextTrimming.CharacterEllipsis };
                content.Children.Add(time);
            }
            Content = content;
            Click += (_, _) => { if (current is not null) edit(current); };
        }

        public void Update(CalendarEvent item, WeekSlot? slot)
        {
            Pressed = null;
            Slot = slot;
            current = item;
            Foreground = BorderBrush = CalendarPalette.Color(item.CalendarId);
            var description = $"{item.Title}\n{CalendarTime.Describe(item)}\n{item.Location}";
            ToolTip = description;
            System.Windows.Automation.AutomationProperties.SetName(this, description);
            if (slot is null) { title.Text = item.Title; return; }
            Height = Math.Min(1440 - slot.StartMinute, Math.Max(20, slot.EndMinute - slot.StartMinute - 2));
            Canvas.SetTop(this, slot.StartMinute);
        }

        public void SetSlotWidth(double width)
        {
            Width = width;
            var item = Slot!.Event;
            // The week ruler uses 24-hour time. Keep just the start when the
            // range would be cut off and omit the time if neither can fit.
            var showTime = width >= 42 && Height >= 39;
            time!.Visibility = showTime ? Visibility.Visible : Visibility.Collapsed;
            time.Text = !showTime ? "" : width < 126
                ? item.Start.ToString("HH:mm", CultureInfo.InvariantCulture)
                : $"{item.Start:t} – {item.End:t}";
            var narrow = width < 42;
            var horizontal = narrow ? 1 : width < 76 ? 3 : 6;
            Padding = new Thickness(horizontal, Height < 25 ? 1 : 3, horizontal, 1);
            title.TextAlignment = narrow ? TextAlignment.Center : TextAlignment.Left;
            title.TextTrimming = narrow ? TextTrimming.None : TextTrimming.CharacterEllipsis;
            title.Text = narrow ? StringInfo.GetNextTextElement(item.Title.TrimStart()) : item.Title;
        }
    }
}
