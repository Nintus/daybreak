using Daymark.Core;

internal static class EngineParityTests
{
    public static void Run(Action<string, Action> test)
    {
        test("Rust and managed layout agree on 2,000 days including short, folded and simultaneous events", () =>
        {
            var random = new Random(19285);
            var day = new DateTime(2026, 11, 1);
            var item = new CalendarEvent(Guid.NewGuid(), "Meeting", day, day.AddHours(1));
            for (var i = 0; i < 2000; i++)
            {
                var slots = new List<WeekSlot>();
                var size = random.Next(2, 180);
                for (var j = 0; j < size; j++)
                {
                    var start = i % 13 == 0 ? 60 : random.Next(1440) + random.NextDouble();
                    var end = Math.Clamp(start + random.Next(-55, 145) + random.NextDouble(), .001, 1440);
                    slots.Add(new(item, start, end, 0, 1));
                }
                slots.Sort((a, b) => a.StartMinute.CompareTo(b.StartMinute));
                var expected = WeekLayout.ManagedColumns(slots);
                CalendarEngine.AssignColumns(slots);
                if (!expected.SequenceEqual(slots)) throw new InvalidOperationException($"Layout mismatch on day {i}.");
            }
        });
        test("Rust matches managed repeat dates for 12,000 deterministic windows", () =>
        {
            var random = new Random(11629);
            for (var i = 0; i < 12_000; i++)
            {
                var seed = DateOnly.FromDayNumber(random.Next(DateOnly.MaxValue.DayNumber + 1));
                var frequency = (RecurrenceFrequency)(i % 4);
                var interval = i % 13 == 0 ? 999 : random.Next(1, 8);
                var weekdays = frequency == RecurrenceFrequency.Weekly && i % 3 != 0
                    ? random.Next(128) | (1 << (int)seed.DayOfWeek) : 0;
                var pattern = frequency == RecurrenceFrequency.Monthly ? (MonthlyPattern)random.Next(3) : MonthlyPattern.DayOfMonth;
                if (pattern == MonthlyPattern.LastWeekday)
                    seed = new(seed.Year, seed.Month, DateTime.DaysInMonth(seed.Year, seed.Month) - random.Next(7));
                var first = Offset(seed, random.Next(-100, 5000));
                var last = Offset(first, random.Next(0, 1097));
                int? count = i % 3 == 0 ? random.Next(1, 3001) : null;
                DateOnly? until = i % 3 == 1 ? Offset(seed, random.Next(0, 5000)) : null;
                Compare(seed, new(frequency, interval, weekdays, pattern, count, until), first, last);
            }
        });
        test("Rust handles multi-page ranges and Gregorian boundaries", () =>
        {
            var seed = DateOnly.MinValue;
            foreach (var frequency in Enum.GetValues<RecurrenceFrequency>())
            {
                Compare(seed, new(frequency, Count: 10000), seed, DateOnly.MaxValue);
                Compare(DateOnly.MaxValue, new(frequency, 999), DateOnly.MaxValue, DateOnly.MaxValue);
                Compare(new(2000, 2, 29), new(frequency, Count: 513), new(2000, 2, 1), new(2400, 3, 1));
            }
            Compare(new(2024, 1, 31), new(RecurrenceFrequency.Monthly, Count: 9999), new(2120, 1, 1), new(2300, 1, 1));
            Compare(new(2024, 1, 31), new(RecurrenceFrequency.Monthly, MonthlyPattern: MonthlyPattern.OrdinalWeekday),
                new(2024, 1, 1), new(2224, 1, 1));
            Compare(new(2024, 1, 31), new(RecurrenceFrequency.Monthly, MonthlyPattern: MonthlyPattern.LastWeekday),
                new(2024, 1, 1), new(2224, 1, 1));
            Compare(new(2026, 12, 13), new(RecurrenceFrequency.Weekly, 3, 127, Count: 10000),
                new(2027, 1, 1), new(2200, 1, 1));
        });
    }

    private static DateOnly Offset(DateOnly date, int days) =>
        DateOnly.FromDayNumber(Math.Clamp(date.DayNumber + days, 0, DateOnly.MaxValue.DayNumber));

    private static void Compare(DateOnly seed, RecurrenceRule rule, DateOnly first, DateOnly last)
    {
        rule.Validate(seed.ToDateTime(TimeOnly.MinValue));
        var bound = Recurrence.CandidateUpperBound(seed, rule, last);
        if (Recurrence.ManagedCandidates(seed, rule, seed, last).Take(bound + 1).Count() > bound)
            throw new InvalidOperationException($"Unsafe COUNT shortcut for {seed:O}, {rule}, {last:O}.");
        var managed = Recurrence.ManagedCandidates(seed, rule, rule.Count.HasValue ? seed : first, last)
            .Take(rule.Count ?? int.MaxValue).Where(day => day >= first);
        var native = CalendarEngine.Candidates(seed, rule, first, last, countInEngine: true);
        if (!managed.SequenceEqual(native))
            throw new InvalidOperationException($"Rust mismatch for {seed:O}, {rule}, {first:O} through {last:O}.");
    }
}
