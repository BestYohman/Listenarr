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
using Listenarr.Tests.Common;
using Microsoft.Data.Sqlite;
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Tests.Features.Infrastructure.Migrations;

[Trait("Area", "Persistence")]
[Trait("Name", "DatabaseMigrationPreflightTests")]
[Trait("Category", "Infrastructure")]
public sealed class DatabaseMigrationPreflightTests : BaseTests
{
    private const string RenamedId = "20250101000000_AddQualityProfileUpgradeAllowed";

    [Fact]
    public async Task NewDatabase_IsStillCreatedInWriteAheadMode()
    {
        var options = OptionsFor(Path.Join(FileService.GetTempDirectory("preflight-new"), "listenarr.db"));

        await using (var context = new ListenArrDbContext(options))
        {
            ListenarrDatabaseMigrationPreflight.RepairLegacyData(context);
            await context.Database.MigrateAsync();
        }

        await using var reread = new ListenArrDbContext(options);
        var mode = (await reread.Database.SqlQueryRaw<string>("SELECT journal_mode AS \"Value\" FROM pragma_journal_mode")
            .ToListAsync()).Single();
        Assert.Equal("wal", mode, ignoreCase: true);
    }

    [Fact]
    public async Task UpgradeAllowedAddedUnderAnEarlierId_IsNotAddedAgain()
    {
        var options = OptionsFor(Path.Join(FileService.GetTempDirectory("preflight-renamed"), "listenarr.db"));
        await using (var context = new ListenArrDbContext(options))
        {
            await context.Database.MigrateAsync();
            await context.Database.ExecuteSqlRawAsync(
                "UPDATE \"__EFMigrationsHistory\" SET \"MigrationId\" = {0} WHERE \"MigrationId\" LIKE '%_AddQualityProfileUpgradeAllowed'",
                RenamedId);
        }

        await using (var updated = new ListenArrDbContext(options))
        {
            Assert.True(ListenarrDatabaseMigrationPreflight.AdoptRenamedUpgradeAllowedMigration(updated));
            await updated.Database.MigrateAsync();
            Assert.Empty(await updated.Database.GetPendingMigrationsAsync());
            Assert.False(ListenarrDatabaseMigrationPreflight.AdoptRenamedUpgradeAllowedMigration(updated));
        }
    }

    private static DbContextOptions<ListenArrDbContext> OptionsFor(string path) =>
        new DbContextOptionsBuilder<ListenArrDbContext>()
            .UseSqlite(new SqliteConnectionStringBuilder { DataSource = path, Pooling = false }.ToString())
            .Options;
}
