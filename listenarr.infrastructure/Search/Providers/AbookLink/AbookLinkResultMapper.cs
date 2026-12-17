using System.Globalization;
using System.Text.RegularExpressions;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>Turns a release thread into a search result.</summary>
internal static partial class AbookLinkResultMapper
{
    private static readonly int[] Bitrates = [320, 256, 224, 192, 160, 128, 112, 96, 80, 64, 48, 32];

    // Half of the sizes and times are typed in by hand, and covers and tags add a little.
    private const double Tolerance = 0.93;

    public static long? ReadId(string? url) =>
        ReleaseUrl().Match(url ?? string.Empty) is { Success: true } match
            && long.TryParse(match.Groups[1].ValueSpan, NumberStyles.None, CultureInfo.InvariantCulture, out var id)
                ? id
                : null;

    public static IndexerSearchResult? Map(AbookLinkRelease release, Indexer indexer)
    {
        if (!long.TryParse(release.Id, NumberStyles.None, CultureInfo.InvariantCulture, out var id)
            || string.IsNullOrWhiteSpace(release.Subject))
        {
            return null;
        }

        var book = release.Book;
        var format = FirstText(release.Details?.Format, book?.Format);
        var size = Math.Max(0, release.Details?.SizeBytes ?? 0);
        var isAbridged = string.Equals(book?.Abridged, "yes", StringComparison.OrdinalIgnoreCase);
        var note = isAbridged && !release.Subject.Contains("abridged", StringComparison.OrdinalIgnoreCase)
            ? " (Abridged)"
            : string.Empty;
        // The page of the release, not a download: that only exists after an unlock.
        var page = $"{AbookLinkClient.SiteUrl}/d/{id.ToString(CultureInfo.InvariantCulture)}";
        return new IndexerSearchResult
        {
            Id = $"abook-link-{id.ToString(CultureInfo.InvariantCulture)}",
            Title = release.Subject.Trim() + note,
            Artist = FirstText(book?.Author) ?? "Unknown",
            Album = FirstText(book?.Title) ?? release.Subject.Trim(),
            IdentityEvidence = new CandidateIdentityEvidence
            {
                ReleaseName = CleanTitle(FirstText(book?.Title) ?? release.Subject) + note,
                Authors = [.. SplitNames(book?.Author)
                    .Select(name => new ContributorEvidence(name, IdentityEvidenceOrigin.ProviderSupplied))]
            },
            Category = "Audiobook",
            Size = size,
            Format = format ?? string.Empty,
            Quality = EstimateQuality(format, size, ReadDuration(FirstText(release.Details?.Duration, book?.Duration))),
            NzbUrl = page,
            ResultUrl = page,
            SourceLink = page,
            DownloadType = "Usenet",
            Source = indexer.Name,
            PublishedDate = release.CreatedAt ?? string.Empty,
            IndexerId = indexer.Id,
            IndexerImplementation = indexer.Implementation,
            Description = release.Details?.Description,
            Publisher = book?.Publisher,
            Narrator = FirstText(release.Details?.Narrator, book?.Narrator)
        };
    }

    /// <summary>
    /// Takes the series and year out of "Tom Hawk 01 - Hawk's Justice (2026)", and writes a full-cast edition the
    /// way book catalogues do. It stays in the title, since it is another recording than the book read by one person.
    /// </summary>
    internal static string CleanTitle(string title)
    {
        var withoutYear = TrailingYear().Replace(title.Trim(), string.Empty);
        return FullCast().Replace(SeriesPrefix().Replace(withoutYear, string.Empty), "(Full-Cast Edition)");
    }

    internal static TimeSpan? ReadDuration(string? text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return null;
        }

        if (ClockDuration().Match(text.Trim()) is { Success: true } clock)
        {
            return new TimeSpan(Number(clock, 1), Number(clock, 2), Number(clock, 3));
        }

        var hours = HoursDuration().Match(text);
        var minutes = MinutesDuration().Match(text);
        var total = new TimeSpan(Number(hours, 1), Number(minutes, 1), 0);
        return total > TimeSpan.Zero ? total : null;
    }

    internal static string? EstimateQuality(string? format, long size, TimeSpan? duration)
    {
        var codec = format?.ToUpperInvariant() switch
        {
            null or "" => null,
            var text when text.Contains("FLAC", StringComparison.Ordinal) => "FLAC",
            var text when text.Contains("M4", StringComparison.Ordinal)
                || text.Contains("AAC", StringComparison.Ordinal) => "AAC",
            var text when text.Contains("MP3", StringComparison.Ordinal) => "MP3",
            _ => null
        };
        if (codec is null or "FLAC" || size <= 0 || duration is not { TotalMinutes: >= 10 } length)
        {
            return codec == "FLAC" ? codec : null;
        }

        var measured = size * 8d / 1000d / length.TotalSeconds;
        var bitrate = measured > 500 ? 0 : Bitrates.FirstOrDefault(step => measured >= step * Tolerance);
        return bitrate > 0 ? $"{codec} {bitrate}kbps" : null;
    }

    private static IEnumerable<string> SplitNames(string? names) =>
        NameSeparator().Split(names ?? string.Empty)
            .Select(name => name.Trim())
            .Where(name => name.Length > 1)
            .Distinct(StringComparer.OrdinalIgnoreCase);

    private static string? FirstText(params string?[] texts) =>
        texts.FirstOrDefault(text => !string.IsNullOrWhiteSpace(text))?.Trim();

    private static int Number(Match match, int group) =>
        int.TryParse(match.Groups[group].ValueSpan, NumberStyles.None, CultureInfo.InvariantCulture, out var number)
            ? number
            : 0;

    [GeneratedRegex(@"^https://abook\.link/d/(\d{1,12})(?![0-9])")]
    private static partial Regex ReleaseUrl();

    [GeneratedRegex(@"\s*\((?:19|20)\d{2}(?:\s*[-/]\s*(?:19|20)\d{2})?\)\s*$")]
    private static partial Regex TrailingYear();

    [GeneratedRegex(@"[\(\[]\s*full[- ]cast(?:\s+audio)?(?:\s+edition)?\s*[\)\]]", RegexOptions.IgnoreCase)]
    private static partial Regex FullCast();

    [GeneratedRegex(@"^.+?\s#?\d{1,3}(?:\.\d)?\s+-\s+(?=\S)")]
    private static partial Regex SeriesPrefix();

    [GeneratedRegex(@"^(\d{1,3}):(\d{2})(?::(\d{2}))?$")]
    private static partial Regex ClockDuration();

    [GeneratedRegex(@"(\d{1,3})\s*(?:h|hrs?|hours?)(?![a-z])", RegexOptions.IgnoreCase)]
    private static partial Regex HoursDuration();

    [GeneratedRegex(@"(\d{1,4})\s*(?:m|mins?|minutes?)(?![a-z])", RegexOptions.IgnoreCase)]
    private static partial Regex MinutesDuration();

    [GeneratedRegex(@"\s*(?:,|;|&|\band\b)\s*", RegexOptions.IgnoreCase)]
    private static partial Regex NameSeparator();
}
