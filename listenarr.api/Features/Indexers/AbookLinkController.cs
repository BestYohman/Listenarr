using Listenarr.Api.Attributes;
using Microsoft.AspNetCore.Mvc;

namespace Listenarr.Api.Features.Indexers;

/// <summary>What Listenarr has used of its limits for abook.link, and the NZBKing account it finds the files with.</summary>
[ApiController]
[Route("api/v{version:apiVersion}/abook-link")]
[Tags("Indexers")]
[RequireAdminOrApiKey]
public class AbookLinkController(IAbookLinkStatus abookLink, INzbKingAccount nzbKing) : ControllerBase
{
    public sealed record AbookLinkOverview(AbookLinkUsage Usage, NzbKingStatus NzbKing, int NotFound);

    public sealed record NzbKingTestResult(bool Success, string Message);

    [HttpGet]
    [ProducesResponseType(typeof(AbookLinkOverview), StatusCodes.Status200OK)]
    public ActionResult<AbookLinkOverview> Get() => Ok(Overview());

    [HttpPut("nzbking")]
    [ProducesResponseType(typeof(AbookLinkOverview), StatusCodes.Status200OK)]
    public ActionResult<AbookLinkOverview> SaveNzbKing([FromBody] NzbKingSettings settings)
    {
        nzbKing.Save(settings);
        return Ok(Overview());
    }

    /// <summary>Signs in at NZBKing and does one search there.</summary>
    [HttpPost("nzbking/test")]
    [ProducesResponseType(typeof(NzbKingTestResult), StatusCodes.Status200OK)]
    public async Task<ActionResult<NzbKingTestResult>> TestNzbKing(CancellationToken cancellationToken)
    {
        var problem = await nzbKing.FindProblemAsync(cancellationToken);
        return Ok(new NzbKingTestResult(problem == null, problem ?? "NZBKing works. Listenarr can search it and sign in."));
    }

    /// <summary>
    /// The releases whose files were not found, with what was searched for. This holds search strings and passwords, so
    /// it must not end up in a cache.
    /// </summary>
    [HttpGet("not-found")]
    [ResponseCache(NoStore = true, Location = ResponseCacheLocation.None)]
    [ProducesResponseType(typeof(IReadOnlyList<AbookLinkNotFound>), StatusCodes.Status200OK)]
    public ActionResult<IReadOnlyList<AbookLinkNotFound>> GetNotFound() => Ok(abookLink.NotFound);

    [HttpDelete("not-found")]
    [ProducesResponseType(StatusCodes.Status204NoContent)]
    public IActionResult ForgetNotFound([FromQuery] long? id)
    {
        abookLink.Forget(id);
        return NoContent();
    }

    private AbookLinkOverview Overview() => new(abookLink.Usage, nzbKing.Status, abookLink.NotFound.Count);
}
