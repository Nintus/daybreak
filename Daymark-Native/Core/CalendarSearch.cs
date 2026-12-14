namespace Daymark.Core;

public static class CalendarSearch
{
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
        var matches = new List<CalendarEvent>();
        foreach (var item in document.Events)
        {
            if (hidden?.Contains(item.CalendarId) == true) continue;
            if (item.Recurrence is not null || item.SeriesId is not null)
            {
                series.Add(item);
                if (Matches(item)) seriesIds.Add(item.SeriesId ?? item.Id);
            }
            else if (Matches(item)) matches.Add(CalendarTime.InZone(item, zone));
        }
        // Include every exception of a matching series. An override that no longer
        // matches the text must still suppress its original occurrence.
        if (seriesIds.Count > 0)
        {
            var matchingSeries = document.WithEvents(series.Where(e => seriesIds.Contains(e.SeriesId ?? e.Id)));
            var first = DateOnly.FromDayNumber(Math.Max(0, anchor.DayNumber - 31));
            var days = Math.Min(397, DateOnly.MaxValue.DayNumber - first.DayNumber);
            matches.AddRange(Recurrence.InRange(matchingSeries, first, days, zone, hidden).Events.Where(Matches));
        }
        return matches.OrderBy(e => e.Start).ThenBy(e => e.Title).Take(200).ToArray();
    }
}
