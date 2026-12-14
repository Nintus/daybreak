internal static class BaselineMain
{
    [STAThread]
    private static void Main(string[] args)
    {
        if (args is not ["--benchmark"] and not ["--benchmark-reduced-motion"])
            throw new ArgumentException("Choose --benchmark or --benchmark-reduced-motion.");
        WindowBenchmark.Run(args[0] == "--benchmark-reduced-motion");
    }
}
