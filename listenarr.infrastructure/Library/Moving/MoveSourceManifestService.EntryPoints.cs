namespace Listenarr.Infrastructure.Library.Moving;

internal sealed partial class MoveSourceManifestService
{
    public Task<MoveSourceManifest> BuildAsync(
        Audiobook audiobook,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(audiobook);
        return BuildCoreAsync(
            audiobook.Id,
            audiobook.BasePath,
            includeContentHashes: true,
            cancellationToken);
    }

    public Task<MoveSourceManifest> BuildPlanAsync(
        AudiobookPathReferenceSnapshot audiobook,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(audiobook);
        return BuildCoreAsync(
            audiobook.AudiobookId,
            audiobook.BasePath,
            includeContentHashes: false,
            cancellationToken);
    }

    public Task<MoveSourceManifest> BuildFromPlanningSnapshotAsync(
        Audiobook audiobook,
        AudiobookFolderOwnershipIndex ownershipIndex,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(audiobook);
        ArgumentNullException.ThrowIfNull(ownershipIndex);
        // The move reads each file before it publishes it. Reading a whole library here as well would keep
        // the request, and every other change to the library, waiting for hours.
        return BuildCoreAsync(audiobook.Id, audiobook.BasePath, includeContentHashes: false,
            cancellationToken, ownershipIndex, audiobook.Files?.ToList() ?? []);
    }
}
