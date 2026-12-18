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

using Listenarr.Application.Search.Indexers.Common;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Application.Search;

[Trait("Name", "IndexerRestsTests")]
[Trait("Category", "Application")]
public sealed class IndexerRestsTests : BaseTests
{
    private sealed class Clock(DateTimeOffset now) : TimeProvider
    {
        public DateTimeOffset Now { get; set; } = now;

        public override DateTimeOffset GetUtcNow() => Now;
    }

    [Fact]
    public void AnIndexerThatAsksAgainRestsLongerUntilItAnswers()
    {
        var clock = new Clock(new DateTimeOffset(2026, 12, 18, 12, 0, 0, TimeSpan.Zero));
        var original = IndexerRests.Clock;
        IndexerRests.Clock = clock;
        try
        {
            const int id = 987_001;
            Assert.Null(IndexerRests.RestingUntil(id));

            Assert.Equal(clock.Now.AddMinutes(15), IndexerRests.Rest(id, null));
            Assert.NotNull(IndexerRests.RestingUntil(id));

            clock.Now = clock.Now.AddMinutes(16);
            Assert.Null(IndexerRests.RestingUntil(id));
            Assert.Equal(clock.Now.AddMinutes(30), IndexerRests.Rest(id, null));

            IndexerRests.Answered(id);
            Assert.Equal(clock.Now.AddMinutes(15), IndexerRests.Rest(id, null));
            Assert.Equal(clock.Now.AddHours(2), IndexerRests.Rest(987_002, TimeSpan.FromHours(2)));
        }
        finally
        {
            IndexerRests.Answered(987_001);
            IndexerRests.Answered(987_002);
            IndexerRests.Clock = original;
        }
    }
}
