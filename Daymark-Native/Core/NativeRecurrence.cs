using System.Buffers;
using System.Runtime.InteropServices;

namespace Daymark.Core;

internal static class NativeRecurrence
{
    // Keep this layout in sync with Engine/src/lib.rs. All dates are DateOnly day numbers.
    [StructLayout(LayoutKind.Sequential)]
    private struct Request
    {
        public int Seed, First, Last, Frequency, Interval, Weekdays, Pattern, Count;
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int Expand(Request request, [In, Out] int[] dates, int capacity);

    private static readonly Expand? expand = Load();
    internal static bool Available => expand is not null;

    private static Expand? Load()
    {
        if (!AppContext.TryGetSwitch("Daymark.RustRecurrence", out var enabled) || !enabled ||
            Environment.GetEnvironmentVariable("DAYMARK_RECURRENCE_ENGINE") == "managed") return null;

        var file = OperatingSystem.IsWindows() ? "daymark_engine.dll" :
            OperatingSystem.IsMacOS() ? "libdaymark_engine.dylib" : "libdaymark_engine.so";
        var path = Path.Combine(AppContext.BaseDirectory, file);
        if (!NativeLibrary.TryLoad(path, typeof(NativeRecurrence).Assembly,
            DllImportSearchPath.UseDllDirectoryForDependencies | DllImportSearchPath.System32, out var library)) return null;
        if (NativeLibrary.TryGetExport(library, "daymark_candidates_v1", out var function))
        {
            // The static delegate and its library live for the process lifetime.
            return Marshal.GetDelegateForFunctionPointer<Expand>(function);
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
                var size = expand!(request, page, capacity);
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
}
