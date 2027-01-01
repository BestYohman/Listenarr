namespace Listenarr.Application.Search.Contracts;

/// <summary>What the settings page may know about the NZBKing account. The secrets stay on the server.</summary>
public sealed record NzbKingStatus(
    bool HasFeedKey,
    string UserName,
    bool HasPassword,
    int SearchesLeft,
    int SearchesToday,
    int MostSearchesADay,
    int DownloadsToday,
    int MostDownloadsADay,
    string? Problem);

/// <param name="FeedKey">The key of the RSS feed. Null or empty keeps the one there is.</param>
/// <param name="UserName">The name to sign in with. Empty stops the use of NZBKing.</param>
/// <param name="Password">Null or empty keeps the one there is.</param>
public sealed record NzbKingSettings(string? FeedKey, string? UserName, string? Password);

/// <summary>The user's own account at NZBKing, where the files of abook.link releases are looked up.</summary>
public interface INzbKingAccount
{
    NzbKingStatus Status { get; }

    void Save(NzbKingSettings settings);

    /// <summary>Signs in and does one search. Returns what is wrong, or null.</summary>
    Task<string?> FindProblemAsync(CancellationToken cancellationToken);
}
