namespace Listenarr.Infrastructure.Persistence;

internal static class AudiobookDeletionIntentQueries
{
    /// <summary>
    /// The deletions that hold their audiobook. A planned one that recorded an error has ended: it deleted
    /// what it could, the library row is kept, and the user may retry it or do anything else.
    /// </summary>
    public static IQueryable<AudiobookDeletionIntent> WhereHoldingAudiobook(
        this IQueryable<AudiobookDeletionIntent> intents) =>
        intents.Where(intent => intent.State != AudiobookDeletionIntentState.Completed
            && (intent.State != AudiobookDeletionIntentState.Planned || intent.Error == null));
}
