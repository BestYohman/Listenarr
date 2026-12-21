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
/// stays stuck for the time set in Settings is given up on, so its release is blocklisted and another is found.
/// </summary>
public static class StalledDownloads
{
    public const string StalledKey = "Stalled";

    /// <summary>A new download waits a while for its first data before it stops counting as active.</summary>
    public static readonly TimeSpan StartingGrace = TimeSpan.FromMinutes(30);

    /// <summary>When the torrent started sitting stuck. The name is older than the partly downloaded rule.</summary>
    public const string StalledSinceKey = "StalledWithNothingSinceUtc";

    /// <summary>How far along the torrent was when it got stuck, so new data restarts the clock.</summary>
    public const string StalledAtProgressKey = "StalledAtProgress";

    /// <summary>Progress has to grow by more than this (in percent) to count as new data.</summary>
    private const double ProgressTolerance = 0.05;

    /// <summary>The message for a torrent that never received anything.</summary>
    public static string GaveUpMessage(TimeSpan after) =>
        $"Nobody shared any of this torrent in {Describe(after)}, so Listenarr gave up on it and will look for another release.";

    /// <summary>The message for a torrent that stopped partway.</summary>
    public static string GaveUpPartwayMessage(TimeSpan after, double progress) =>
        string.Create(
            CultureInfo.InvariantCulture,
            $"Nobody shared the rest of this torrent in {Describe(after)} ({progress:0.#}% had downloaded), so Listenarr gave up on it and will look for another release.");

    /// <summary>
    /// Why Listenarr gives up on a torrent now, or null to keep waiting. A torrent is stuck when the client says
    /// it is stalled and either it has received nothing, or no seeders are connected. The clock starts when it is
    /// first seen stuck, so time waiting in the client's queue does not count, and it starts again whenever new
    /// data arrives. It is cleared as soon as the torrent is queued, paused or moving.
    /// </summary>
    public static string? GiveUpReason(Download download, QueueItem item, DateTime utcNow, StalledLimits limits)
    {
        ArgumentNullException.ThrowIfNull(download);
        ArgumentNullException.ThrowIfNull(item);

        var nothing = item.Downloaded <= 0 && item.Progress <= 0 && download.Progress <= 0;
        var stuck = item.Stalled && (nothing || (item.Seeders ?? 0) == 0);
        if (!stuck)
        {
            download.Metadata.Remove(StalledSinceKey);
            download.Metadata.Remove(StalledAtProgressKey);
            return null;
        }

        var progress = double.IsFinite(item.Progress) ? Math.Clamp(item.Progress, 0, 100) : 0;
        if (!TryReadTime(download, out var since))
        {
            Stamp(download, utcNow, progress);
            return null;
        }

        if (!TryReadProgress(download, out var stampedProgress))
        {
            // Stamped by an older build that only watched torrents at nothing; keep its clock.
            download.SetMetadata(StalledAtProgressKey, progress.ToString("R", CultureInfo.InvariantCulture));
        }
        else if (progress > stampedProgress + ProgressTolerance)
        {
            Stamp(download, utcNow, progress);
            return null;
        }

        var limit = nothing ? limits.Nothing : limits.Partial;
        if (limit is not { } after || utcNow - since < after)
        {
            return null;
        }

        return nothing ? GaveUpMessage(after) : GaveUpPartwayMessage(after, progress);
    }

    /// <summary>Whether a download is getting data, or is new enough that it may still start.</summary>
    public static bool IsMoving(Download download, DateTime utcNow) =>
        utcNow - download.StartedAt < StartingGrace
            || !string.Equals(download.GetMetadataString(StalledKey), bool.TrueString, StringComparison.OrdinalIgnoreCase);

    private static void Stamp(Download download, DateTime utcNow, double progress)
    {
        download.SetMetadata(StalledSinceKey, utcNow.ToString("O", CultureInfo.InvariantCulture));
        download.SetMetadata(StalledAtProgressKey, progress.ToString("R", CultureInfo.InvariantCulture));
    }

    private static bool TryReadTime(Download download, out DateTime since) =>
        DateTime.TryParse(
            download.GetMetadataString(StalledSinceKey),
            CultureInfo.InvariantCulture,
            DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,
            out since);

    private static bool TryReadProgress(Download download, out double progress) =>
        double.TryParse(
            download.GetMetadataString(StalledAtProgressKey),
            NumberStyles.Float,
            CultureInfo.InvariantCulture,
            out progress);

    private static string Describe(TimeSpan after)
    {
        var hours = (int)Math.Round(after.TotalHours);
        return hours == 1 ? "1 hour" : $"{hours} hours";
    }
}
