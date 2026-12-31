namespace Listenarr.Application.Search.Indexers.Common;

/// <summary>Which indexers automatic searches must leave alone.</summary>
public static class IndexerSchedule
{
    /// <summary>
    /// abook.link allows few requests, so its books are looked up one by one on a schedule of their own. A round over
    /// all missing books would use up a day's worth within minutes.
    /// </summary>
    public static bool HasItsOwn(Indexer indexer) =>
        string.Equals(indexer.Implementation, "AbookLink", StringComparison.OrdinalIgnoreCase);
}
