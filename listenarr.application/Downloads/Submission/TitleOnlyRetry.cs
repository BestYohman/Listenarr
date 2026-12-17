using Listenarr.Application.Search.Scoring;
using Listenarr.Application.Search.Upgrades;
using Microsoft.Extensions.Logging;

namespace Listenarr.Application.Downloads.Submission;

/// <summary>
/// Decides whether a book is searched for again without its author. Release names often leave the author out or
/// write initials in another way. Finding only other books is as good as finding nothing.
/// </summary>
public static class TitleOnlyRetry
{
    public static async Task<bool> IsNeededAsync(
        Audiobook audiobook,
        IReadOnlyCollection<SearchResult>? results,
        IReadOnlyCollection<Download> earlierDownloads,
        IBlocklistService blocklist,
        IAutomaticSearchScoringService scoring,
        ILogger logger,
        CancellationToken cancellationToken = default)
    {
        if (results is not { Count: > 0 })
        {
            return true;
        }

        var usable = UpgradeCandidatePolicy.ExcludeAlreadyTried(
            await BlockedReleaseFilter.ExcludeAsync(blocklist, audiobook.Id, [.. results], logger), earlierDownloads);
        if (usable.Count == 0)
        {
            return true;
        }

        var assessment = await scoring.ScoreAsync(audiobook, usable, audiobook.QualityProfile!, cancellationToken);
        return assessment.Candidates.All(candidate => !candidate.Identity.IsConfirmed || !candidate.Compatibility.IsCompatible);
    }

    /// <summary>The results of both searches, each release once.</summary>
    public static List<SearchResult> Combine(IEnumerable<SearchResult>? first, IEnumerable<SearchResult>? second) =>
        [.. (first ?? []).Concat(second ?? []).DistinctBy(result => (result.IndexerId, result.Id, result.Title, result.Size))];
}
