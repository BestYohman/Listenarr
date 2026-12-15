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

/// <summary>Settings for what happens to the old copy when a better one replaces it.</summary>
[ApiController]
[Route("api/v{version:apiVersion}/upgrades")]
[Tags("Upgrades")]
[RequireAdminOrApiKey]
public class UpgradesController(IUpgradeSettingsStore settingsStore) : ControllerBase
{
    [HttpGet("settings")]
    [ProducesResponseType(typeof(UpgradeSettings), StatusCodes.Status200OK)]
    public async Task<ActionResult<UpgradeSettings>> GetSettings(CancellationToken cancellationToken)
    {
        return Ok(await settingsStore.GetAsync(cancellationToken));
    }

    [HttpPut("settings")]
    [ProducesResponseType(typeof(UpgradeSettings), StatusCodes.Status200OK)]
    [ProducesResponseType(StatusCodes.Status400BadRequest)]
    public async Task<ActionResult<UpgradeSettings>> SaveSettings(
        [FromBody] UpgradeSettings settings,
        CancellationToken cancellationToken)
    {
        var problems = await settingsStore.ValidateAsync(settings, cancellationToken);
        if (problems.Count > 0)
        {
            return BadRequest(new { message = string.Join(" ", problems), errors = problems });
        }

        await settingsStore.SaveAsync(settings, cancellationToken);
        return Ok(await settingsStore.GetAsync(cancellationToken));
    }
}
