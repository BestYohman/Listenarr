using Listenarr.Domain.Common;

namespace Listenarr.Application.Audiobooks.Files;

/// <summary>
/// Which audiobook each tracked file belongs to, so a file chosen for import can be recognised as
/// part of a book that is already in the library.
/// </summary>
public static class TrackedFileOwners
{
    public static async Task<IReadOnlyDictionary<string, int>> LoadAsync(
        FileSystemPathSemantics semantics,
        IAudiobookRepository audiobookRepository,
        IAudiobookFileRepository fileRepository,
        CancellationToken cancellationToken)
    {
        var owners = new Dictionary<string, int>(semantics.Comparer);
        var basePaths = new Dictionary<int, string?>();
        foreach (var audiobook in await audiobookRepository
            .GetOtherPathReferenceSnapshotsAsync(audiobookId: 0, cancellationToken))
        {
            basePaths[audiobook.AudiobookId] = audiobook.BasePath;
            Add(audiobook.AudiobookId, audiobook.FilePath);
        }

        foreach (var file in await fileRepository
            .GetOtherPathReferenceSnapshotsAsync(audiobookId: 0, cancellationToken))
        {
            Add(file.AudiobookId, file.Path);
        }

        return owners;

        void Add(int audiobookId, string? storedPath)
        {
            if (!string.IsNullOrWhiteSpace(storedPath)
                && AudiobookExclusiveFolderReference.TryResolveStoredFilePath(
                    basePaths.GetValueOrDefault(audiobookId), storedPath, semantics, out var path))
            {
                owners.TryAdd(path, audiobookId);
            }
        }
    }
}
