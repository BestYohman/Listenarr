using System.Text.RegularExpressions;
using Listenarr.Infrastructure.SystemDiagnostics.Updates;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Architecture;

/// <summary>
/// Listenarr updates itself from this fork's releases only. If a merge from the original project ever brings
/// an updater of its own, that would put the original version over this fork, so the build has to stop and
/// say so first.
/// </summary>
[Trait("Name", "ForkUpdateSourceTests")]
[Trait("Category", "Architecture")]
public sealed partial class ForkUpdateSourceTests : BaseTests
{
    private static readonly string[] SourceFolders =
        ["listenarr.domain", "listenarr.application", "listenarr.infrastructure", "listenarr.api", Path.Join("fe", "src")];

    private static readonly HashSet<string> SourceExtensions =
        new(StringComparer.OrdinalIgnoreCase) { ".cs", ".csproj", ".json", ".ts", ".vue" };

    private const string UpdaterFile = "ForkReleaseSource.cs";

    // A setting that nothing acts on: it is only declared, written to new config files and typed.
    private static readonly HashSet<string> KnownUpdateSettingFiles =
        new(StringComparer.OrdinalIgnoreCase) { "StartupConfig.cs", "StartupConfigService.cs", "index.ts" };

    [Fact]
    public void OnlyTheForksOwnUpdater_LooksForNewVersions()
    {
        var root = TestUtils.FindRepositoryRoot();
        var files = SourceFolders
            .SelectMany(folder => Directory.EnumerateFiles(Path.Join(root, folder), "*", SearchOption.AllDirectories))
            .Where(file => SourceExtensions.Contains(Path.GetExtension(file)))
            .Where(file => !Path.GetRelativePath(root, file)
                .Split(Path.DirectorySeparatorChar)
                .Any(part => part is "bin" or "obj" or "publish" or "wwwroot" or "node_modules" or "__tests__"))
            .ToList();
        Assert.NotEmpty(files);

        var found = files
            .Where(file => Path.GetFileName(file) != UpdaterFile)
            .Where(file => File.ReadAllText(file) is var text
                && (UpdateSource().IsMatch(text)
                    || UpdateSetting().IsMatch(text) && !KnownUpdateSettingFiles.Contains(Path.GetFileName(file))))
            .Select(file => Path.GetRelativePath(root, file))
            .ToList();

        Assert.True(
            found.Count == 0,
            "These files may look for or install new versions. In this fork that must never use the original "
            + $"project's releases, see FORK.md: {string.Join(", ", found)}");
    }

    [Fact]
    public void TheUpdater_OnlyKnowsThisFork()
    {
        Assert.Equal("BestYohman/Listenarr", ForkReleaseSource.Repository);
        Assert.StartsWith("https://github.com/BestYohman/Listenarr/", ForkReleaseSource.PageUrl(1), StringComparison.Ordinal);

        var source = File.ReadAllText(Path.Join(
            TestUtils.FindRepositoryRoot(),
            "listenarr.infrastructure", "SystemDiagnostics", "Updates", UpdaterFile));
        Assert.DoesNotContain("Listenarrs/", source, StringComparison.OrdinalIgnoreCase);
        // Every address is made from the one constant above.
        Assert.All(
            AnyAddress().Matches(source).Select(match => match.Value),
            address => Assert.Contains("{Repository}", address, StringComparison.Ordinal));
    }

    [GeneratedRegex(@"https?://[^\s""]+")]
    private static partial Regex AnyAddress();

    [GeneratedRegex(
        @"api\.github\.com|github\.com/[^\s""'/]+/[^\s""'/]+/releases|releases/(?:latest|download)|ghcr\.io"
        + @"|velopack|netsparkle|squirrel\.windows|autoupdater\.net",
        RegexOptions.IgnoreCase)]
    private static partial Regex UpdateSource();

    [GeneratedRegex("updatemechanism", RegexOptions.IgnoreCase)]
    private static partial Regex UpdateSetting();
}
