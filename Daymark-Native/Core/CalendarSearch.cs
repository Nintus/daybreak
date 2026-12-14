namespace Daymark.Core;

public static class CalendarSearch
{
    private const int Limit = 200;
    private readonly record struct Match(CalendarEvent Item, int Order);

    // Keep the latest result at the head so earlier matches can replace it.
    private static readonly IComparer<Match> LatestFirst = Comparer<Match>.Create((left, right) =>
    {
        var byTime = right.Item.Start.CompareTo(left.Item.Start);
        if (byTime != 0) return byTime;
        var byTitle = string.Compare(right.Item.Title, left.Item.Title, StringComparison.CurrentCulture);
        return byTitle != 0 ? byTitle : right.Order.CompareTo(left.Order);
    });

    // Unbounded series have no finite 'all results'. Search their nearby past and next year,
    // while retaining all-time search for individual appointments.
    public static IReadOnlyList<CalendarEvent> Find(CalendarDocument document, string query, DateOnly anchor,
        TimeZoneInfo zone, ISet<string>? hidden = null)
    {
        query = query.Trim();
        if (query.Length == 0) return [];
        var multiline = query.Contains('\n');
        bool Matches(CalendarEvent e) => multiline
            ? (e.Title + "\n" + e.Location + "\n" + e.Notes).Contains(query, StringComparison.OrdinalIgnoreCase)
            : e.Title.Contains(query, StringComparison.OrdinalIgnoreCase)
                || e.Location.Contains(query, StringComparison.OrdinalIgnoreCase)
                || e.Notes.Contains(query, StringComparison.OrdinalIgnoreCase);

        var seriesIds = new HashSet<Guid>();
        var series = new List<CalendarEvent>();
        var matches = new PriorityQueue<CalendarEvent, Match>(LatestFirst);
        var order = 0;
        void Consider(CalendarEvent item, bool projected)
        {
            // Most broad searches can reject late appointments without converting
            // their instants, copying the event, or allocating a sort key.
            if (matches.Count == Limit)
            {
                var last = matches.Peek().Start;
                if (projected || item.TimeZoneId is null)
                {
                    if (item.Start > last) return;
                }
                else if (item.StartUtc!.Value.Ticks - TimeSpan.TicksPerDay > last.Ticks) return;
            }
            var local = projected ? item : CalendarTime.InZone(item, zone);
            var key = new Match(local, order++);
            if (matches.Count < Limit) matches.Enqueue(local, key);
            else matches.EnqueueDequeue(local, key);
        }
        foreach (var item in document.Events)
        {
            if (hidden?.Contains(item.CalendarId) == true) continue;
            if (item.Recurrence is not null || item.SeriesId is not null)
            {
                series.Add(item);
                if (Matches(item)) seriesIds.Add(item.SeriesId ?? item.Id);
            }
            else if (Matches(item)) Consider(item, projected: false);
        }
        // Include every exception of a matching series. An override that no longer
        // matches the text must still suppress its original occurrence.
        if (seriesIds.Count > 0)
        {
            var matchingSeries = document.WithEvents(series.Where(e => seriesIds.Contains(e.SeriesId ?? e.Id)));
            var first = DateOnly.FromDayNumber(Math.Max(0, anchor.DayNumber - 31));
            var days = Math.Min(397, DateOnly.MaxValue.DayNumber - first.DayNumber);
            foreach (var occurrence in Recurrence.InRange(matchingSeries, first, days, zone, hidden).Events)
                if (Matches(occurrence)) Consider(occurrence, projected: true);
        }
        var result = new CalendarEvent[matches.Count];
        for (var i = result.Length - 1; i >= 0; i--) result[i] = matches.Dequeue();
        return result;
    }
}
