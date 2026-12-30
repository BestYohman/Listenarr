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

namespace Listenarr.Application.Downloads.Contracts;

/// <summary>Imports books that something other than Listenarr downloaded into the watched folder.</summary>
public interface IWatchedFolderProcessor
{
    /// <summary>What the last check found, for the settings page.</summary>
    WatchedFolderReport Report { get; }

    Task RunCycleAsync(CancellationToken cancellationToken);
}

/// <summary>Adds the books put into the automatic import folder to the library, and imports them.</summary>
public interface IAutoImportProcessor
{
    /// <summary>What the last check found, for the settings page.</summary>
    WatchedFolderReport Report { get; }

    Task RunCycleAsync(CancellationToken cancellationToken);

    /// <summary>
    /// Says which book a folder is, for one that could not be told by itself. It is imported at the next check.
    /// </summary>
    /// <returns>False when that folder is not waiting for a choice.</returns>
    bool Choose(string chooseId, string asin, string region);
}

/// <summary>What a check of the folder found.</summary>
/// <param name="CheckedAt">When it was checked, or null when that has not happened yet.</param>
/// <param name="Problem">Why the folder could not be checked, or null.</param>
/// <param name="Items">The books found there, and the last ones sent for import.</param>
public sealed record WatchedFolderReport(
    DateTimeOffset? CheckedAt,
    string? Problem,
    IReadOnlyList<WatchedFolderItem> Items)
{
    public static WatchedFolderReport Empty { get; } = new(null, null, []);
}

/// <summary>One book in the folder.</summary>
/// <param name="Name">Its name on disk.</param>
/// <param name="Message">What happened to it.</param>
/// <param name="ChooseId">Set when the owner can say which book it is.</param>
/// <param name="Title">The title it seems to have, to search for.</param>
/// <param name="Author">The author it seems to have, to search for.</param>
public sealed record WatchedFolderItem(
    string Name,
    string Message,
    string? ChooseId = null,
    string? Title = null,
    string? Author = null);
