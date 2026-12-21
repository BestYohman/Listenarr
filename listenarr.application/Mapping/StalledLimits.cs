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
namespace Listenarr.Application.Mapping;

/// <summary>How long a stalled torrent is kept before Listenarr gives up on it. Null never gives up.</summary>
/// <param name="Nothing">For a torrent that has received nothing at all.</param>
/// <param name="Partial">For a partly downloaded torrent with no seeders connected and no new data.</param>
public readonly record struct StalledLimits(TimeSpan? Nothing, TimeSpan? Partial)
{
    /// <summary>The limits a new install starts with.</summary>
    public static StalledLimits Default { get; } = From(new UpgradeSettings());

    /// <summary>The limits set in Settings.</summary>
    public static StalledLimits From(UpgradeSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        return new StalledLimits(Hours(settings.StalledGiveUpHours), Hours(settings.StalledPartialGiveUpHours));
    }

    private static TimeSpan? Hours(int hours) => hours > 0 ? TimeSpan.FromHours(hours) : null;
}
