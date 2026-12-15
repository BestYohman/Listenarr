using Microsoft.AspNetCore.Mvc;

namespace Listenarr.Api.Features.Library;

/// <summary>Shows and ends the hold that an interrupted file operation keeps on an audiobook.</summary>
[ApiController]
[Route("api/v{version:apiVersion}/library/{id:int}/lock")]
[Tags("Library")]
public sealed class AudiobookLockController(
    IAudiobookUnlockService unlockService,
    ILibraryFilesystemMutationGate mutationGate) : ControllerBase
{
    /// <summary>
    /// Tell whether an unfinished operation keeps Listenarr from changing this audiobook's files.
    /// </summary>
    /// <param name="id">Audiobook ID.</param>
    /// <param name="cancellationToken">Request cancellation token.</param>
    [HttpGet]
    [ProducesResponseType<AudiobookLockState>(StatusCodes.Status200OK)]
    public async Task<ActionResult<AudiobookLockState>> GetState(int id, CancellationToken cancellationToken) =>
        Ok(await unlockService.GetStateAsync(id, cancellationToken));

    /// <summary>
    /// End the unfinished operation. The audiobook keeps the files that the library lists.
    /// </summary>
    /// <param name="id">Audiobook ID.</param>
    /// <param name="cancellationToken">Request cancellation token.</param>
    [HttpDelete]
    [ProducesResponseType<AudiobookUnlockResult>(StatusCodes.Status200OK)]
    public async Task<ActionResult<AudiobookUnlockResult>> Unlock(int id, CancellationToken cancellationToken)
    {
        mutationGate.EnsureReady();
        return Ok(await unlockService.UnlockAsync(id, cancellationToken));
    }
}
