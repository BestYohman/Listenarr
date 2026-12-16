using System.Text.RegularExpressions;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Architecture;

/// <summary>
/// Listenarr does not update itself. If a merge from the original project ever brings that in, it would
/// fetch the original version and put it over this fork, so the build has to stop and say so first.
/// </summary>
[Trait("Name", "ForkUpdateSourceTests")]
[Trait("Category", "Architecture")]
public sealed partial class ForkUpdateSourceTests : BaseTests
{
    private static readonly string[] SourceFolders =
        ["listenarr.domain", "listenarr.application", "listenarr.infrastructure", "listenarr.api", Path.Join("fe", "src")];

    private static readonly HashSet<string> SourceExtensions =
        new(StringComparer.OrdinalIgnoreCase) { ".cs", ".csproj", ".json", ".ts", ".vue" };

    // A setting that nothing acts on: it is only declared, written to new config files and typed.
    private static readonly HashSet<string> KnownUpdateSettingFiles =
        new(StringComparer.OrdinalIgnoreCase) { "StartupConfig.cs", "StartupConfigService.cs", "index.ts" };

    [Fact]
    public void App_DoesNotLookForOrInstallNewVersions()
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

    [GeneratedRegex(
        @"api\.github\.com|github\.com/[^\s""'/]+/[^\s""'/]+/releases|releases/(?:latest|download)|ghcr\.io"
        + @"|velopack|netsparkle|squirrel\.windows|autoupdater\.net",
        RegexOptions.IgnoreCase)]
    private static partial Regex UpdateSource();

    [GeneratedRegex("updatemechanism", RegexOptions.IgnoreCase)]
    private static partial Regex UpdateSetting();
}
