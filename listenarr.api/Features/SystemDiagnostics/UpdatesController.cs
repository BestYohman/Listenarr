using Listenarr.Api.Attributes;
using Microsoft.AspNetCore.Mvc;

namespace Listenarr.Api.Features.SystemDiagnostics;

/// <summary>New builds of this fork: look for them, and put them in place of the running one.</summary>
[ApiController]
[Route("api/v{version:apiVersion}/system/updates")]
[Tags("System")]
[RequireAdminOrApiKey]
public class UpdatesController(IApplicationUpdateService updates) : ControllerBase
{
    public sealed record AutomaticUpdates(bool Automatic);

    [HttpGet]
    [ProducesResponseType(typeof(ApplicationUpdateStatus), StatusCodes.Status200OK)]
    public async Task<ActionResult<ApplicationUpdateStatus>> GetStatus(CancellationToken cancellationToken) =>
        Ok(await updates.GetStatusAsync(cancellationToken));

    /// <summary>Asks GitHub for the newest build now.</summary>
    [HttpPost("check")]
    [ProducesResponseType(typeof(ApplicationUpdateStatus), StatusCodes.Status200OK)]
    public async Task<ActionResult<ApplicationUpdateStatus>> Check(CancellationToken cancellationToken) =>
        Ok(await updates.CheckAsync(cancellationToken));

    /// <summary>Installs the newest build. Listenarr restarts when no files are being moved or imported.</summary>
    [HttpPost("install")]
    [ProducesResponseType(typeof(ApplicationUpdateStatus), StatusCodes.Status202Accepted)]
    public async Task<ActionResult<ApplicationUpdateStatus>> Install(CancellationToken cancellationToken) =>
        Accepted(await updates.RequestInstallAsync(cancellationToken));

    [HttpPut("automatic")]
    [ProducesResponseType(typeof(ApplicationUpdateStatus), StatusCodes.Status200OK)]
    public async Task<ActionResult<ApplicationUpdateStatus>> SetAutomatic(
        [FromBody] AutomaticUpdates request,
        CancellationToken cancellationToken) =>
        Ok(await updates.SetAutomaticAsync(request.Automatic, cancellationToken));
}
