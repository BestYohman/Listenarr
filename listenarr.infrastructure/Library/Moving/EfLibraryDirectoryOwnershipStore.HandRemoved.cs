using Listenarr.Domain.Common;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Infrastructure.Library.Moving;

internal sealed partial class EfLibraryDirectoryOwnershipStore
{
    /// <summary>
    /// Whether a folder is gone although its library folder is there: the user removed or renamed it. A
    /// library folder that is away, such as an unplugged drive, proves nothing.
    /// </summary>
    private static async Task<bool> WasRemovedByHandAsync(
        ListenArrDbContext db,
        string path,
        FileSystemPathSemantics semantics,
        CancellationToken cancellationToken)
    {
        try
        {
            _ = File.GetAttributes(path);
            return false;
        }
        catch (Exception exception) when (
            FileSystemSafety.IsProvenMissingPathException(exception))
        {
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            return false;
        }

        var libraryFolder = (await db.RootFolders.AsNoTracking()
                .Select(root => root.Path)
                .ToListAsync(cancellationToken))
            .Select(stored => FileSystemPathIdentity.TryCanonicalizeUnambiguousStoredAbsolutePathForHost(
                stored, out var canonical, out _) ? canonical : null)
            .Where(root => root != null && FileSystemPathIdentity.IsSameOrInside(path, root, semantics))
            .MaxBy(root => root!.Length);
        if (libraryFolder == null)
        {
            return false;
        }

        try
        {
            // An empty folder on other systems may be the mount point of a disk that is away.
            return Directory.Exists(libraryFolder)
                && (OperatingSystem.IsWindows() || Directory.EnumerateFileSystemEntries(libraryFolder).Any());
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    private async Task ForgetAsync(long ownershipId, CancellationToken cancellationToken)
    {
        await using var db = await dbContextFactory.CreateDbContextAsync(cancellationToken);
        if (await db.LibraryDirectoryOwnershipPathMigrations
            .AnyAsync(migration => migration.OwnershipId == ownershipId, cancellationToken))
        {
            return;
        }

        var ownership = await db.LibraryDirectoryOwnerships
            .SingleOrDefaultAsync(candidate => candidate.Id == ownershipId, cancellationToken);
        if (ownership == null)
        {
            return;
        }

        MarkForgotten(ownership, timeProvider.GetUtcNow().UtcDateTime);
        await db.SaveChangesAsync(cancellationToken);
    }

    private static void MarkForgotten(LibraryDirectoryOwnership ownership, DateTime now)
    {
        ownership.State = LibraryDirectoryOwnershipState.Removed;
        ownership.PathOwnershipKey = null;
        ownership.ManagedRootFolderId = null;
        ownership.StateReason = null;
        ownership.UpdatedAt = now;
    }
}
