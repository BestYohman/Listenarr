namespace Listenarr.Application.Search.Contracts;

/// <summary>How much of its own limits for abook.link Listenarr has used, for the settings page.</summary>
public sealed record AbookLinkUsage(
    int RequestsToday,
    int MostRequestsADay,
    int UnlocksToday,
    int MostUnlocksADay,
    int BooksLookedUp,
    DateTimeOffset? PausedUntil,
    string? Problem);

/// <summary>What came of a book that Listenarr looked up at abook.link by itself.</summary>
public sealed record AbookLinkResult(DateTimeOffset At, string Title, string Result);

/// <summary>A release that Listenarr gave up on and that the user wants before all others.</summary>
/// <param name="AudiobookId">The book in the library.</param>
/// <param name="Title">What the release is called on the blocklist.</param>
public sealed record AbookLinkFirst(int AudiobookId, string Title);

/// <summary>When the next book is looked up, how many books go first, and what came of the last ones.</summary>
public sealed record AbookLinkPlan(DateTimeOffset? Next, int First, IReadOnlyList<AbookLinkResult> Latest);

/// <summary>A release that was unlocked, but whose files were on none of the search sites.</summary>
/// <param name="Id">The number of the release at abook.link.</param>
/// <param name="Title">What the release is called there.</param>
/// <param name="At">When its files were looked for.</param>
/// <param name="SearchString">The search string as abook.link gives it.</param>
/// <param name="SearchedFor">What was searched for.</param>
/// <param name="Password">The password of the files, if any.</param>
/// <param name="Report">What each site answered.</param>
public sealed record AbookLinkNotFound(
    long Id,
    string Title,
    DateTimeOffset At,
    string SearchString,
    string SearchedFor,
    string? Password,
    string Report);

public interface IAbookLinkStatus
{
    AbookLinkUsage Usage { get; }

    AbookLinkPlan Plan { get; }

    /// <summary>The releases whose files were not found, the last one first.</summary>
    IReadOnlyList<AbookLinkNotFound> NotFound { get; }

    /// <summary>Takes one release off that list, or all of them.</summary>
    void Forget(long? id);

    /// <summary>Replaces the books that go before all others.</summary>
    void PutFirst(IReadOnlyList<AbookLinkFirst> books);

    /// <summary>Makes it time for the next book, if abook.link is on.</summary>
    void GetOneNow();
}

/// <summary>Looks one book up at abook.link, when it is time for the next one.</summary>
public interface IAbookLinkLookupProcessor
{
    Task RunCycleAsync(CancellationToken cancellationToken);
}
