using System.Globalization;
using System.Net.Http.Json;
using System.Security.Cryptography;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>A published build of this fork.</summary>
public sealed record ForkRelease(int Build, long Size, string? Sha256);

public interface IForkReleaseSource
{
    /// <summary>The newest published build with a Windows download, or null when there is none.</summary>
    Task<ForkRelease?> FindNewestAsync(CancellationToken cancellationToken);

    /// <summary>Downloads a build and checks it against its published checksum.</summary>
    Task DownloadAsync(ForkRelease release, string file, CancellationToken cancellationToken);
}

/// <summary>
/// The only place updates come from: the releases of this fork. The original project's releases do not have
/// this fork's changes, so they are never looked at. ForkUpdateSourceTests guards that.
/// </summary>
public sealed partial class ForkReleaseSource(IHttpClientFactory clients) : IForkReleaseSource
{
    public const string HttpClientName = "fork-updates";
    public const string Repository = "BestYohman/Listenarr";
    public const string PackageName = "listenarr-upgrades-win-x64.zip";
    /// <summary>
    /// For the build's own test of an update. Only an address on the same PC is accepted, so this cannot
    /// point an installation at somebody else's files.
    /// </summary>
    public const string TestFeedVariable = "LISTENARR_UPDATE_TEST_FEED";
    private const string ChecksumName = PackageName + ".sha256";
    private const long LargestPackage = 1024L * 1024 * 1024;

    public static string PageUrl(int build) => $"https://github.com/{Repository}/releases/tag/upgrades-{build}";

    public async Task<ForkRelease?> FindNewestAsync(CancellationToken cancellationToken)
    {
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        timeout.CancelAfter(TimeSpan.FromSeconds(60));
        using var client = clients.CreateClient(HttpClientName);
        var releases = await client.GetFromJsonAsync<List<Release>>(ListUrl(), timeout.Token) ?? [];
        return releases
            .Where(release => !release.Draft)
            .Select(ToForkRelease)
            .OfType<ForkRelease>()
            .MaxBy(release => release.Build);
    }

    public async Task DownloadAsync(ForkRelease release, string file, CancellationToken cancellationToken)
    {
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        timeout.CancelAfter(TimeSpan.FromHours(1));
        using var client = clients.CreateClient(HttpClientName);
        var published = await client.GetStringAsync(DownloadUrl(release.Build, ChecksumName), timeout.Token);
        var expected = published.Split(' ', '\t', '\r', '\n')[0];
        if (!Sha256Pattern().IsMatch(expected)
            || release.Sha256 != null && !expected.Equals(release.Sha256, StringComparison.OrdinalIgnoreCase))
        {
            throw new InvalidDataException("The checksum of the new build is missing or does not match.");
        }

        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        using var response = await client.GetAsync(
            DownloadUrl(release.Build, PackageName), HttpCompletionOption.ResponseHeadersRead, timeout.Token);
        response.EnsureSuccessStatusCode();
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        await using (var source = await response.Content.ReadAsStreamAsync(timeout.Token))
        await using (var target = new FileStream(file, FileMode.Create, FileAccess.Write, FileShare.None))
        {
            var buffer = new byte[81920];
            long total = 0;
            int count;
            while ((count = await source.ReadAsync(buffer, timeout.Token)) > 0)
            {
                total += count;
                if (total > release.Size)
                {
                    throw new InvalidDataException("The download is larger than the published build.");
                }

                hash.AppendData(buffer, 0, count);
                await target.WriteAsync(buffer.AsMemory(0, count), timeout.Token);
            }
        }

        if (!Convert.ToHexString(hash.GetHashAndReset()).Equals(expected, StringComparison.OrdinalIgnoreCase))
        {
            throw new InvalidDataException("The download does not match its published checksum.");
        }
    }

    private static ForkRelease? ToForkRelease(Release release)
    {
        var tag = TagPattern().Match(release.TagName ?? string.Empty);
        var package = release.Assets?.FirstOrDefault(asset => asset.Name == PackageName);
        return tag.Success
            && package is { Size: > 0 and <= LargestPackage }
            && release.Assets!.Any(asset => asset.Name == ChecksumName)
                ? new ForkRelease(
                    int.Parse(tag.Groups[1].ValueSpan, CultureInfo.InvariantCulture),
                    package.Size,
                    package.Digest?.StartsWith("sha256:", StringComparison.Ordinal) == true
                        ? package.Digest["sha256:".Length..]
                        : null)
                : null;
    }

    private static string ListUrl() => TestFeed() is { } feed
        ? $"{feed}/releases.json"
        : $"https://api.github.com/repos/{Repository}/releases?per_page=100";

    private static string DownloadUrl(int build, string name) => TestFeed() is { } feed
        ? $"{feed}/upgrades-{build}/{name}"
        : $"https://github.com/{Repository}/releases/download/upgrades-{build}/{name}";

    internal static string? TestFeed() =>
        Uri.TryCreate(Environment.GetEnvironmentVariable(TestFeedVariable), UriKind.Absolute, out var feed)
        && feed.Scheme == Uri.UriSchemeHttp
        && feed.IsLoopback
            ? feed.GetLeftPart(UriPartial.Path).TrimEnd('/')
            : null;

    [GeneratedRegex(@"^upgrades-(\d{1,8})$")]
    private static partial Regex TagPattern();

    [GeneratedRegex("^[0-9a-fA-F]{64}$")]
    private static partial Regex Sha256Pattern();

    private sealed record Release(
        [property: JsonPropertyName("tag_name")] string? TagName,
        [property: JsonPropertyName("draft")] bool Draft,
        [property: JsonPropertyName("assets")] List<Asset>? Assets);

    private sealed record Asset(
        [property: JsonPropertyName("name")] string? Name,
        [property: JsonPropertyName("size")] long Size,
        [property: JsonPropertyName("digest")] string? Digest);
}
