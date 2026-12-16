using Listenarr.Domain.Common;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Infrastructure.Library.Moving;

public sealed partial class RootFolderRelocationService
{
    private static bool HasFileReferences(Audiobook audiobook) =>
        audiobook.Files is { Count: > 0 } || !string.IsNullOrWhiteSpace(audiobook.FilePath);

    /// <summary>
    /// Wanted books have a folder but no files yet, so no move job carries them. They take the new library
    /// path together with the library folder itself.
    /// </summary>
    private static async Task PointEmptyBooksAtTargetAsync(
        ListenArrDbContext db,
        RootFolder root,
        string targetPath,
        FileSystemPathSemantics targetSemantics,
        CancellationToken cancellationToken)
    {
        if (RootFolderPathSemantics.ResolvePersisted(root) is not { } persisted)
        {
            return;
        }

        var sourceSemantics = persisted.Semantics;
        var candidates = await db.Audiobooks
            .Include(audiobook => audiobook.Files)
            .Where(audiobook => audiobook.BasePath != null
                && (audiobook.FilePath == null || audiobook.FilePath == "")
                && !db.AudiobookFiles.Any(file => file.AudiobookId == audiobook.Id))
            .ToListAsync(cancellationToken);
        foreach (var audiobook in candidates)
        {
            if (FileSystemPathIdentity.TryCanonicalizeUnambiguousStoredAbsolutePathForHost(
                    audiobook.BasePath ?? string.Empty,
                    out var folder,
                    out _)
                && FileSystemPathIdentity.IsSameOrInside(folder, root.Path, sourceSemantics))
            {
                audiobook.BasePath = MapTargetPath(
                    root.Path, targetPath, folder, sourceSemantics, targetSemantics);
            }
        }
    }
}
