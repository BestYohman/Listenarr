namespace Listenarr.Application.Audiobooks.Contracts;

/// <param name="Locked">Whether an unfinished operation keeps Listenarr from changing the book's files.</param>
/// <param name="Reason">What holds the book, in words for the user.</param>
/// <param name="CanUnlock">False while the operation is still running or belongs to a library move.</param>
public sealed record AudiobookLockState(bool Locked, string? Reason, bool CanUnlock);

/// <param name="Unlocked">Whether the book can be changed again.</param>
/// <param name="Message">What happened, in words for the user.</param>
/// <param name="LeftFiles">Extra copies, checked to hold what the book's own files hold.</param>
/// <param name="FilesToCheck">Other files that were left, any of which may be the better or the only copy.</param>
public sealed record AudiobookUnlockResult(
    bool Unlocked,
    string Message,
    IReadOnlyList<string> LeftFiles,
    IReadOnlyList<string> FilesToCheck);

/// <summary>
/// Lets the user end an interrupted move, organize, import or deletion that still holds a book. The book
/// keeps the files that the library lists; a listed file that was already carried off is put back. No
/// file is deleted except leftovers that are proven to be copies.
/// </summary>
public interface IAudiobookUnlockService
{
    Task<AudiobookLockState> GetStateAsync(int audiobookId, CancellationToken cancellationToken = default);

    Task<AudiobookUnlockResult> UnlockAsync(int audiobookId, CancellationToken cancellationToken = default);
}
