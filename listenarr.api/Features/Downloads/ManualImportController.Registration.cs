using Listenarr.Api.Dtos.ManualImport;
using Listenarr.Domain.Common;

namespace Listenarr.Api.Features.Downloads;

public partial class ManualImportController
{
    private Task<bool> RegisterPublishedManualImportAsync(
        Audiobook audiobook,
        AudiobookFileOwnershipCheckResult initialOwnership,
        IAudiobookFileRegistrationLease registrationLease,
        string authoritativeBasePath,
        CancellationToken cancellationToken)
    {
        return _audiobookFileService.RegisterPublishedGenerationWithBasePathAsync(
            audiobook,
            initialOwnership,
            registrationLease,
            authoritativeBasePath,
            "manual-import",
            cancellationToken);
    }

    private async Task<IReadOnlyDictionary<string, int>> LoadSourceOwnersAsync(
        FileAction action,
        FileSystemPathSemantics? sourceSemantics,
        CancellationToken cancellationToken) =>
        action != FileAction.Move || !sourceSemantics.HasValue || _audiobookFileRepository == null
            ? new Dictionary<string, int>()
            : await TrackedFileOwners.LoadAsync(
                sourceSemantics.Value, _audiobookRepository, _audiobookFileRepository, cancellationToken);

    /// <summary>
    /// Moving a file that another library book tracks would leave that book without it.
    /// </summary>
    private static ManualImportResultDto? RefuseMovingAnotherBooksFile(
        ManualImportItemDto item,
        FileAction action,
        IReadOnlyDictionary<string, int> sourceOwners) =>
        action == FileAction.Move
        && !string.IsNullOrWhiteSpace(item.FullPath)
        && sourceOwners.TryGetValue(Path.GetFullPath(item.FullPath), out var owner)
        && owner != item.MatchedAudiobookId
            ? ManualImportResultDto.FailureResult(
                "This file already belongs to another book in the library. Copy it instead, or delete that book first.",
                item.FullPath)
            : null;
}
