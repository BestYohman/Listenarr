/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 */

using Listenarr.Infrastructure.Persistence.Repositories;
using Listenarr.Tests.Common;
using Microsoft.Data.Sqlite;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Persistence;

[Trait("Name", "SearchDueAfterProfileChangeTests")]
[Trait("Category", "Infrastructure")]
public sealed class SearchDueAfterProfileChangeTests : BaseTests
{
    [Fact]
    public async Task SavingAProfile_MakesOnlyItsBooksDueAgain_LongestWaitingFirst()
    {
        // Given: books searched an hour ago with two profiles, and one searched long ago
        using var connection = new SqliteConnection("Filename=:memory:");
        connection.Open();
        var options = new DbContextOptionsBuilder<ListenArrDbContext>().UseSqlite(connection).Options;
        var now = DateTime.UtcNow;
        var any = new QualityProfile { Name = "Any" };
        var other = new QualityProfile { Name = "Other" };
        await using (var seed = new ListenArrDbContext(options))
        {
            await seed.Database.EnsureCreatedAsync();
            seed.Audiobooks.AddRange(
                Book("Two days ago", other, now.AddDays(-2)),
                Book("Three days ago", other, now.AddDays(-3)),
                Book("Not due", other, now.AddHours(-1)),
                Book("Big Summer", any, now.AddHours(-1)));
            await seed.SaveChangesAsync();
        }

        // When
        await using (var db = new ListenArrDbContext(options))
        {
            var service = new QualityProfileService(
                new QualityProfileRepository(db), NullLogger<QualityProfileService>.Instance);
            await service.UpdateAsync(await db.QualityProfiles.AsNoTracking().SingleAsync(p => p.Name == "Any"));
        }

        // Then
        await using var check = new ListenArrDbContext(options);
        var due = await new AudiobookRepository(check).GetMonitoredAudiobooksForSearchAsync(now.AddDays(-1));
        Assert.Equal(["Big Summer", "Three days ago", "Two days ago"], due.Select(book => book.Title));
    }

    private static Audiobook Book(string title, QualityProfile profile, DateTime lastSearch) => new()
    {
        Title = title,
        Monitored = true,
        QualityProfile = profile,
        LastSearchTime = lastSearch
    };
}
