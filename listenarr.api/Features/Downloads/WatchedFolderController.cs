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

/// <summary>What Listenarr found in the folder it watches for downloads made by hand.</summary>
[ApiController]
[Route("api/v{version:apiVersion}/watched-folder")]
[Tags("Downloads")]
[RequireAdminOrApiKey]
public class WatchedFolderController(IWatchedFolderProcessor processor) : ControllerBase
{
    [HttpGet]
    [ProducesResponseType(typeof(WatchedFolderReport), StatusCodes.Status200OK)]
    public ActionResult<WatchedFolderReport> Get() => Ok(processor.Report);
}
