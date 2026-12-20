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
using System.Globalization;

namespace Listenarr.Application.Mapping;

/// <summary>
/// Torrents the client gets no data for. They do not count towards the limit on active downloads, and one that
/// has received nothing at all in six hours is given up on, so its release is blocklisted and another is found.
/// </summary>
public static class StalledDownloads
{
    public const string StalledKey = "Stalled";

    public const string GaveUpMessage =
        "Nobody shared any of this torrent in 6 hours, so Listenarr gave up on it and will look for another release.";

    /// <summary>How long a torrent may sit at nothing received before Listenarr gives up on it.</summary>
    public static readonly TimeSpan GiveUpAfter = TimeSpan.FromHours(6);

    /// <summary>A new download waits a while for its first data before it stops counting as active.</summary>
    public static readonly TimeSpan StartingGrace = TimeSpan.FromMinutes(30);

    /// <summary>When the torrent last started sitting stalled with nothing received.</summary>
    public const string StalledSinceKey = "StalledWithNothingSinceUtc";

    /// <summary>
    /// Whether a torrent has sat stalled, with nothing received, for six hours in a row. The clock starts when it is
    /// first seen stalled, not when it was grabbed, so time spent waiting in the client's queue does not count; it
    /// is noted on the download, and cleared as soon as the torrent is queued, paused or receiving data.
    /// </summary>
    public static bool HasGivenUp(Download download, QueueItem item, DateTime utcNow)
    {
        var stalledWithNothing = item.Stalled
            && item.Downloaded <= 0
            && item.Progress <= 0
            && download.Progress <= 0;
        if (!stalledWithNothing)
        {
            download.Metadata.Remove(StalledSinceKey);
            return false;
        }

        if (!DateTime.TryParse(
                download.GetMetadataString(StalledSinceKey),
                CultureInfo.InvariantCulture,
                DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,
                out var since))
        {
            download.SetMetadata(StalledSinceKey, utcNow.ToString("O", CultureInfo.InvariantCulture));
            return false;
        }

        return utcNow - since >= GiveUpAfter;
    }

    /// <summary>Whether a download is getting data, or is new enough that it may still start.</summary>
    public static bool IsMoving(Download download, DateTime utcNow) =>
        utcNow - download.StartedAt < StartingGrace
            || !string.Equals(download.GetMetadataString(StalledKey), bool.TrueString, StringComparison.OrdinalIgnoreCase);
}
