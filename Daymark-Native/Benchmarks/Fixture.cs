using Daymark.Core;

internal static class Fixture
{
    internal static readonly DateOnly Anchor = new(2026, 11, 1);

    // Fixed IDs and dates keep the exact same meetings in each engine's input.
    internal static CalendarDocument Mixed(int size, DateOnly anchor)
    {
        var origin = anchor.ToDateTime(new TimeOnly(9, 0));
        var events = new List<CalendarEvent>(size);
        var chicago = CalendarTime.FindZone("America/Chicago");
        for (var i = 1; i <= size; i++)
        {
            var start = origin.AddDays(i * 137 % 3653 - 2922).AddMinutes(15 * (i % 32));
            var allDay = i % 17 == 0;
            if (allDay) start = start.Date;
            var end = allDay ? start.AddDays(1 + i % 3) : start.AddMinutes(30 + 15 * (i % 5));
            RecurrenceRule? rule = (i % 500) switch
            {
                0 => new(RecurrenceFrequency.Weekly, Count: 520),
                1 => new(RecurrenceFrequency.Monthly, MonthlyPattern: MonthlyPattern.OrdinalWeekday),
                2 => new(RecurrenceFrequency.Yearly),
                3 => new(RecurrenceFrequency.Daily, 2, Count: 365),
                _ => null
            };
            var title = i % 101 == 0 ? $"Planning review {i}" : $"Appointment {i}";
            var item = new CalendarEvent(new Guid(i, 0, 0, new byte[8]), title, start, end, allDay,
                Location: i % 3 == 0 ? "Conference room" : "Studio", Notes: "Quarterly briefing and action items",
                CalendarId: i % 4 == 0 ? "work" : "personal", Recurrence: rule);
            events.Add(!allDay && i % 4 == 0 ? CalendarTime.Anchor(item, chicago) : item);
        }
        return new(3, events, [CalendarDefinition.Personal, new("work", "Work", "Teal")]);
    }

    internal static CalendarDocument Series(TimeZoneInfo? zone = null)
    {
        var events = new List<CalendarEvent>();
        for (var i = 1; i <= 512; i++)
        {
            var start = new DateTime(2016, 1, 1, 9, 0, 0).AddDays(i % 366);
            var rule = (i % 4) switch
            {
                0 => new RecurrenceRule(RecurrenceFrequency.Daily, Count: 5000),
                1 => new RecurrenceRule(RecurrenceFrequency.Weekly, 2, 127, Count: 3000),
                2 => new RecurrenceRule(RecurrenceFrequency.Monthly, MonthlyPattern: MonthlyPattern.OrdinalWeekday, Count: 160),
                _ => new RecurrenceRule(RecurrenceFrequency.Yearly, Count: 12)
            };
            var item = new CalendarEvent(new Guid(i, 0, 0, new byte[8]), "Standup", start, start.AddMinutes(15), Recurrence: rule);
            events.Add(zone is null ? item : CalendarTime.Anchor(item, zone));
        }
        return new(3, events);
    }

    internal static List<CalendarEvent> Overlapping(int count)
    {
        var origin = Anchor.ToDateTime(new TimeOnly(8, 0));
        return Enumerable.Range(1, count).Select(i =>
        {
            var start = origin.AddMinutes(i * 83 % 360);
            var end = start.AddMinutes(i * 19 % 180 + 1);
            return new CalendarEvent(new Guid(i, 0, 0, new byte[8]), "Busy", start, end);
        }).ToList();
    }

    internal static CalendarDocument WithExceptions()
    {
        // An early-morning rule spans a spring gap. Alternating series have
        // either an exception moved from outside the view or a cancellation.
        var newYork = CalendarTime.FindZone("America/New_York");
        var events = new List<CalendarEvent>();
        for (var i = 1; i <= 64; i++)
        {
            var start = new DateTime(2026, 1, 1, 2, 30, 0);
            var master = CalendarTime.Anchor(new CalendarEvent(new Guid(i, 0, 0, new byte[8]), "Review",
                start, start.AddMinutes(15), Recurrence: new(RecurrenceFrequency.Daily, Count: 320)), newYork);
            var cancel = i % 2 == 0;
            var original = cancel ? start.AddDays(308) : start.AddDays(12);
            var moved = cancel ? original : start.AddDays(311).AddHours(8);
            var exception = new CalendarEvent(new Guid(i, 1, 0, new byte[8]), cancel ? "Review" : "Rescheduled",
                moved, moved.AddMinutes(15), SeriesId: master.Id, OriginalStart: original, IsCancelled: cancel);
            events.Add(master);
            events.Add(CalendarTime.Anchor(exception, newYork));
        }
        return new(3, events);
    }
}
