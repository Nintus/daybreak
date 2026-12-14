using System.Buffers;
using System.Runtime.InteropServices;

namespace Daymark.Core;

public static class CalendarEngine
{
    // Keep this layout in sync with Engine/src/lib.rs. All dates are DateOnly day numbers.
    [StructLayout(LayoutKind.Sequential)]
    private struct Request
    {
        public int Seed, First, Last, Frequency, Interval, Weekdays, Pattern, Count;
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int Expand(Request request, [In, Out] int[] dates, int capacity);

    [StructLayout(LayoutKind.Sequential)]
    private struct Slot
    {
        public double Start, End;
        public int Column, Columns;
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int Layout([In, Out] Slot[] slots, int length);

    private sealed record Functions(Expand Expand, Layout Layout);
    private static readonly Functions? native = Load();
    public static bool UsingRust => native is not null;

    private static Functions? Load()
    {
        if (!AppContext.TryGetSwitch("Daymark.RustEngine", out var enabled) || !enabled ||
            Environment.GetEnvironmentVariable("DAYMARK_ENGINE") == "managed") return null;

        var file = OperatingSystem.IsWindows() ? "daymark_engine.dll" :
            OperatingSystem.IsMacOS() ? "libdaymark_engine.dylib" : "libdaymark_engine.so";
        var path = Path.Combine(AppContext.BaseDirectory, file);
        if (!NativeLibrary.TryLoad(path, typeof(CalendarEngine).Assembly,
            DllImportSearchPath.UseDllDirectoryForDependencies | DllImportSearchPath.System32, out var library)) return null;
        if (NativeLibrary.TryGetExport(library, "daymark_candidates_v1", out var expand) &&
            NativeLibrary.TryGetExport(library, "daymark_layout_v1", out var layout))
        {
            // The static delegates and their library live for the process lifetime.
            return new(Marshal.GetDelegateForFunctionPointer<Expand>(expand),
                Marshal.GetDelegateForFunctionPointer<Layout>(layout));
        }
        NativeLibrary.Free(library);
        return null;
    }

    internal static IEnumerable<DateOnly> Candidates(DateOnly seed, RecurrenceRule rule, DateOnly first, DateOnly last,
        bool countInEngine)
    {
        var request = new Request
        {
            Seed = seed.DayNumber, First = first.DayNumber,
            Last = Math.Min(last.DayNumber, rule.Until?.DayNumber ?? last.DayNumber),
            Frequency = (int)rule.Frequency, Interval = rule.Interval, Weekdays = rule.Weekdays,
            Pattern = (int)rule.MonthlyPattern, Count = countInEngine ? rule.Count ?? 0 : 0
        };
        if (request.First > request.Last || request.Seed > request.Last) yield break;

        const int capacity = 256;
        var page = ArrayPool<int>.Shared.Rent(capacity);
        try
        {
            while (request.First <= request.Last)
            {
                var size = native!.Expand(request, page, capacity);
                if (size is < 0 or > capacity) throw new InvalidDataException("Invalid calendar engine response.");
                for (var i = 0; i < size; i++)
                {
                    var day = page[i];
                    if (day < request.First || day < request.Seed || day > request.Last)
                        throw new InvalidDataException("The calendar engine returned dates out of order or range.");
                    request.First = day + 1;
                    yield return DateOnly.FromDayNumber(day);
                }
                if (size < capacity) yield break;
            }
        }
        finally { ArrayPool<int>.Shared.Return(page); }
    }

    internal static void AssignColumns(List<WeekSlot> slots)
    {
        var buffer = ArrayPool<Slot>.Shared.Rent(slots.Count);
        try
        {
            for (var i = 0; i < slots.Count; i++)
                buffer[i] = new Slot { Start = slots[i].StartMinute, End = slots[i].EndMinute };
            if (native!.Layout(buffer, slots.Count) != slots.Count)
                throw new InvalidDataException("Invalid calendar layout response.");
            for (var i = 0; i < slots.Count; i++)
            {
                var entry = buffer[i];
                if (entry.Column < 0 || entry.Column >= entry.Columns || entry.Columns > slots.Count)
                    throw new InvalidDataException("The calendar engine returned an invalid column.");
                if (entry.Columns != 1)
                    slots[i] = slots[i] with { Column = entry.Column, ColumnCount = entry.Columns };
            }
        }
        finally { ArrayPool<Slot>.Shared.Return(buffer); }
    }
}
