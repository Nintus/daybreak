using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using Daymark.Core;

namespace Daymark.Windows;

internal sealed class MonthDayButton : Button
{
    public DateOnly Date { get; private set; }
    private bool inMonth, today;
    private readonly TextBlock dateLabel = new() { FontSize = 13,
        VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
    private readonly Border dateBadge = new() { Width = 26, Height = 26, CornerRadius = new CornerRadius(13),
        HorizontalAlignment = HorizontalAlignment.Left };
    private readonly TextBlock count = new() { FontSize = 10, Foreground = NativeTheme.Muted, VerticalAlignment = VerticalAlignment.Center,
        HorizontalAlignment = HorizontalAlignment.Right, Visibility = Visibility.Collapsed, ToolTip = "Select this day to see the full schedule." };
    private readonly StackPanel list = new() { ClipToBounds = true };
    private IReadOnlyList<CalendarEvent> events = [];
    private int slots;

    public MonthDayButton(Action<DateOnly> select)
    {
        Style = NativeTheme.Style("CalendarDay");
        Padding = new Thickness(8);
        Margin = new Thickness(0);
        ClipToBounds = true;
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        VerticalContentAlignment = VerticalAlignment.Stretch;
        var content = new Grid();
        content.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        content.RowDefinitions.Add(new RowDefinition());
        var heading = new DockPanel { Height = 28 };
        DockPanel.SetDock(count, Dock.Right);
        heading.Children.Add(count);
        dateBadge.Child = dateLabel;
        heading.Children.Add(dateBadge);
        content.Children.Add(heading);
        Grid.SetRow(list, 1);
        content.Children.Add(list);
        Content = content;
        SizeChanged += (_, e) =>
        {
            var available = Math.Clamp((int)((e.NewSize.Height - 44) / 18), 0, 3);
            if (slots == available) return;
            slots = available;
            UpdatePreviews();
        };
        Click += (_, _) => select(Date);
    }

    public void SelectDay(bool selected)
    {
        Background = selected ? NativeTheme.Soft : inMonth ? NativeTheme.Surface : NativeTheme.Subtle;
        BorderBrush = selected && SystemParameters.HighContrast ? NativeTheme.Accent : NativeTheme.Line;
        BorderThickness = selected && SystemParameters.HighContrast ? new Thickness(2) : new Thickness(0, 0, 1, 1);
        dateLabel.FontWeight = today || selected ? FontWeights.SemiBold : FontWeights.Normal;
    }

    public void Update(DateOnly date, bool inMonth, bool selected, bool today, IReadOnlyList<CalendarEvent> events)
    {
        Date = date;
        this.inMonth = inMonth;
        this.today = today;
        this.events = events;
        dateLabel.Text = date.Day.ToString();
        dateLabel.Foreground = today ? NativeTheme.OnAccent : inMonth ? NativeTheme.Ink : NativeTheme.Muted;
        dateBadge.Background = today ? NativeTheme.Accent : Brushes.Transparent;
        SelectDay(selected);
        var summary = events.Count == 1 ? "1 event" : $"{events.Count} events";
        ToolTip = $"{date:D}\n{summary}";
        System.Windows.Automation.AutomationProperties.SetName(this, $"{date:D}, {summary}");
        UpdatePreviews();
    }

    private void UpdatePreviews()
    {
        var visible = Math.Min(events.Count, slots);
        count.Text = $"+{events.Count - visible}";
        count.Visibility = events.Count > visible ? Visibility.Visible : Visibility.Collapsed;
        while (list.Children.Count < visible)
            list.Children.Add(new Border { CornerRadius = new CornerRadius(4), Padding = new Thickness(4, 1, 4, 1),
                Margin = new Thickness(0, 3, 0, 0),
                Child = new TextBlock { FontSize = 11, TextTrimming = TextTrimming.CharacterEllipsis } });
        for (var i = 0; i < list.Children.Count; i++)
        {
            var row = (Border)list.Children[i];
            var title = (TextBlock)row.Child;
            row.Visibility = i < visible ? Visibility.Visible : Visibility.Collapsed;
            if (i >= visible)
            {
                title.Text = "";
                title.ToolTip = null;
                continue;
            }
            var item = events[i];
            row.Background = item.AllDay ? NativeTheme.TealSoft : NativeTheme.Soft;
            title.Text = item.Title;
            title.ToolTip = item.Title;
            title.Foreground = CalendarPalette.Color(item.CalendarId);
        }
    }
}
