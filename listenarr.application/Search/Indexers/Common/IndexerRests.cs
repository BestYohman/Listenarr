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
using System.Collections.Concurrent;

namespace Listenarr.Application.Search.Indexers.Common;

/// <summary>
/// Indexers that asked Listenarr to slow down, and when they may be searched again. Like Sonarr, the wait grows
/// each time an indexer asks again before it has answered normally, and a normal answer resets it.
/// </summary>
public static class IndexerRests
{
    private static readonly TimeSpan FirstRest = TimeSpan.FromMinutes(15);
    private static readonly TimeSpan LongestRest = TimeSpan.FromHours(3);
    private static readonly ConcurrentDictionary<int, (DateTimeOffset Until, TimeSpan Length)> Rests = new();

    internal static TimeProvider Clock { get; set; } = TimeProvider.System;

    /// <summary>When the indexer may be searched again, or null when it may be searched now.</summary>
    public static DateTimeOffset? RestingUntil(int indexerId) =>
        Rests.TryGetValue(indexerId, out var rest) && rest.Until > Clock.GetUtcNow() ? rest.Until : null;

    /// <summary>Rest the indexer for as long as it asked, or longer each time it asks again.</summary>
    public static DateTimeOffset Rest(int indexerId, TimeSpan? asked)
    {
        var now = Clock.GetUtcNow();
        var rest = Rests.AddOrUpdate(
            indexerId,
            _ => Next(now, FirstRest, asked),
            (_, previous) => Next(now, previous.Length * 2, asked));
        return rest.Until;
    }

    /// <summary>The indexer answered normally, so the next request to slow down starts from the shortest rest.</summary>
    public static void Answered(int indexerId) => Rests.TryRemove(indexerId, out _);

    internal static void Clear() => Rests.Clear();

    private static (DateTimeOffset Until, TimeSpan Length) Next(DateTimeOffset now, TimeSpan grown, TimeSpan? asked)
    {
        var length = grown > LongestRest ? LongestRest : grown;
        if (asked is { } wanted && wanted > length)
        {
            length = wanted > TimeSpan.FromHours(24) ? TimeSpan.FromHours(24) : wanted;
        }

        return (now + length, length);
    }
}
