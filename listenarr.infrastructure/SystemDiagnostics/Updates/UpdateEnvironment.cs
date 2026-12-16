using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>The running copy of Listenarr, and whether it can be replaced.</summary>
public sealed partial record UpdateEnvironment(
    string InstallFolder,
    string Executable,
    string Version,
    int? Build,
    bool CanInstall)
{
    public static UpdateEnvironment Detect(IHostEnvironment host)
    {
        var version = new ApplicationVersionService(host).Resolve();
        var executable = Environment.ProcessPath ?? string.Empty;
        var build = ReadBuild(version);
        return new UpdateEnvironment(
            AppContext.BaseDirectory,
            executable,
            version,
            build,
            build.HasValue
                && OperatingSystem.IsWindows()
                && RuntimeInformation.ProcessArchitecture == Architecture.X64
                && !host.IsEnvironment("Test")
                && Path.TrimEndingDirectorySeparator(AppContext.BaseDirectory).Equals(
                    Path.GetDirectoryName(executable), StringComparison.OrdinalIgnoreCase));
    }

    /// <summary>The number in a version such as 1.11.5-upgrades.24, which only this fork's build gives.</summary>
    public static int? ReadBuild(string? version) =>
        BuildPattern().Match(version ?? string.Empty) is { Success: true } match
            ? int.Parse(match.Groups[1].ValueSpan, CultureInfo.InvariantCulture)
            : null;

    /// <summary>
    /// Whether Listenarr runs without a window that can be seen, as a service does. It is then started again
    /// the same way. Windows Terminal hides the window that stands in for its tab, which does not count.
    /// </summary>
    public static bool HasHiddenWindow()
    {
        if (!OperatingSystem.IsWindows())
        {
            return true;
        }

        var window = GetConsoleWindow();
        if (window == 0)
        {
            return true;
        }

        var name = new StringBuilder(64);
        _ = GetClassName(window, name, name.Capacity);
        return name.ToString() == "ConsoleWindowClass" && !IsWindowVisible(window);
    }

    [GeneratedRegex(@"-upgrades\.(\d{1,8})(?!\d)")]
    private static partial Regex BuildPattern();

    [DllImport("kernel32.dll")]
    private static extern nint GetConsoleWindow();

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsWindowVisible(nint window);

    [DllImport("user32.dll", EntryPoint = "GetClassNameW", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(nint window, StringBuilder name, int capacity);
}
