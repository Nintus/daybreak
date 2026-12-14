using Daymark.Core;

namespace Daymark.Windows;

public sealed record ZoneChoice(string? Id, string Label)
{
    // Windows reads the localized display names from the registry. Overlap that
    // one-time work with loading the theme and calendar before the first render.
    private static readonly Lazy<IReadOnlyList<ZoneChoice>> Choices = new(() =>
        new[] { new ZoneChoice(null, "Floating — same clock time everywhere") }
        .Concat(TimeZoneInfo.GetSystemTimeZones().Select(zone =>
        {
            var id = CalendarTime.ZoneId(zone);
            return new ZoneChoice(id, $"{id} · {zone.DisplayName}");
        })).ToArray());

    public static IReadOnlyList<ZoneChoice> All => Choices.Value;
    internal static void Preload() => _ = Task.Run(() => All);
}
