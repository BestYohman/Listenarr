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

using Listenarr.Infrastructure.Configuration.Upgrades;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Configuration.Upgrades
{
    [Trait("Name", nameof(JsonUpgradeSettingsStoreTests))]
    [Trait("Category", "Configuration")]
    public sealed class JsonUpgradeSettingsStoreTests : BaseTests
    {
        [Fact]
        public async Task SaveAsync_RoundTripsAndDropsBlankFolders()
        {
            var store = Store();
            Assert.Empty((await store.GetAsync()).RecycleBinPaths);
            var bin = FileService.GetTempDirectory("bin");

            await store.SaveAsync(new UpgradeSettings { RecycleBinPaths = [$" {bin} ", "", bin], RecycleBinCleanupDays = 30 });

            var saved = await store.GetAsync();
            Assert.Equal(bin, Assert.Single(saved.RecycleBinPaths));
            Assert.Equal(30, saved.RecycleBinCleanupDays);
        }

        [Fact]
        public async Task ValidateAsync_RefusesFoldersThatWouldBeScannedOrCannotBeUsed()
        {
            var library = FileService.GetTempDirectory("library");
            var inside = Directory.CreateDirectory(Path.Join(library, "_Deleted")).FullName;
            var outside = FileService.GetTempDirectory("outside");
            await _rootFolderRepository.AddAsync(new RootFolderBuilder().WithName("Books").WithPath(library).Build());
            var store = Store();

            Assert.Empty(await store.ValidateAsync(new UpgradeSettings { RecycleBinPaths = [outside] }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { RecycleBinPaths = [inside] }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { RecycleBinPaths = [library] }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { RecycleBinPaths = ["_Deleted"] }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { RecycleBinPaths = [Path.Join(outside, "missing")] }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { RecycleBinCleanupDays = -1 }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { MaxActiveMissingDownloads = -1 }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { StalledGiveUpHours = -1 }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { StalledPartialGiveUpHours = UpgradeSettings.MaxStalledHours + 1 }));
        }

        [Fact]
        public async Task WatchedFolder_IsKeptAndMustBeAFolderOutsideTheLibrary()
        {
            var library = FileService.GetTempDirectory("library");
            var inside = Directory.CreateDirectory(Path.Join(library, "Incoming")).FullName;
            var downloads = FileService.GetTempDirectory("downloads");
            await _rootFolderRepository.AddAsync(new RootFolderBuilder().WithName("Books").WithPath(library).Build());
            var store = Store();

            Assert.Empty(await store.ValidateAsync(new UpgradeSettings { WatchedFolder = $" {downloads} " }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { WatchedFolder = inside }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { WatchedFolder = library }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { WatchedFolder = "downloads" }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { WatchedFolder = Path.Join(downloads, "missing") }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { WatchedFolder = Path.GetPathRoot(downloads)! }));

            var dropped = Directory.CreateDirectory(Path.Join(downloads, "Add")).FullName;
            Assert.Empty(await store.ValidateAsync(new UpgradeSettings { AutoImportFolder = dropped, AutoImportLibrary = library }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { AutoImportFolder = inside }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { AutoImportFolder = dropped, WatchedFolder = downloads }));
            Assert.Single(await store.ValidateAsync(new UpgradeSettings { AutoImportFolder = dropped, AutoImportLibrary = downloads }));

            await store.SaveAsync(new UpgradeSettings { WatchedFolder = $" {downloads} " });
            Assert.Equal(downloads, (await store.GetAsync()).WatchedFolder);
        }

        [Fact]
        public async Task GetAsync_FileFromAnEarlierBuild_LimitsNewBooksToo()
        {
            var file = _applicationPathService.ResolveFromConfig("upgrades.json");
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            await File.WriteAllTextAsync(file, """{ "maxActiveDownloads": 3 }""");

            var settings = await Store().GetAsync();

            Assert.Equal(3, settings.MaxActiveDownloads);
            Assert.Equal(10, settings.MaxActiveMissingDownloads);
            Assert.Equal(6, settings.StalledGiveUpHours);
            Assert.Equal(24, settings.StalledPartialGiveUpHours);
        }

        [Fact]
        public async Task SaveAsync_KeepsTheStalledTorrentLimits()
        {
            var store = Store();

            await store.SaveAsync(new UpgradeSettings
            {
                StalledGiveUpHours = 0,
                StalledPartialGiveUpHours = 48,
            });

            var saved = await store.GetAsync();
            Assert.Equal(0, saved.StalledGiveUpHours);
            Assert.Equal(48, saved.StalledPartialGiveUpHours);
        }

        private JsonUpgradeSettingsStore Store() => new(
            _applicationPathService,
            _provider.GetRequiredService<IServiceScopeFactory>(),
            NullLogger<JsonUpgradeSettingsStore>.Instance);
    }
}
