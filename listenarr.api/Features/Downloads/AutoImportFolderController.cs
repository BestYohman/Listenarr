/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program. If not, see <https://www.gnu.org/licenses/>.
 */

using Listenarr.Api.Attributes;
using Microsoft.AspNetCore.Mvc;

namespace Listenarr.Api.Features.Downloads;

/// <summary>The folder whose books are added to the library and imported by themselves.</summary>
[ApiController]
[Route("api/v{version:apiVersion}/auto-import-folder")]
[Tags("Downloads")]
[RequireAdminOrApiKey]
public class AutoImportFolderController(IAutoImportProcessor processor) : ControllerBase
{
    /// <summary>Which book a folder is.</summary>
    public sealed record ChooseBookRequest(string ChooseId, string Asin, string? Region);

    [HttpGet]
    [ProducesResponseType(typeof(WatchedFolderReport), StatusCodes.Status200OK)]
    public ActionResult<WatchedFolderReport> Get() => Ok(processor.Report);

    /// <summary>Says which book it is, for one that Listenarr could not tell by itself.</summary>
    [HttpPost("choose")]
    [ProducesResponseType(StatusCodes.Status204NoContent)]
    [ProducesResponseType(StatusCodes.Status400BadRequest)]
    [ProducesResponseType(StatusCodes.Status404NotFound)]
    public IActionResult Choose([FromBody] ChooseBookRequest request)
    {
        if (string.IsNullOrWhiteSpace(request.Asin))
        {
            return BadRequest(new { message = "That book has no Audible number (ASIN). Choose another one." });
        }

        return processor.Choose(request.ChooseId, request.Asin, string.IsNullOrWhiteSpace(request.Region) ? "us" : request.Region)
            ? NoContent()
            : NotFound(new { message = "This one is no longer waiting for a choice." });
    }
}
