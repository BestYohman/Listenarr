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
namespace Listenarr.Tests.Features.Application.Configuration.Core
{
    public class StartupConfigServiceTests
    {
        private static async Task WithConfigAsync(string? contents, Func<Func<StartupConfigService>, string, Task> test)
        {
            var root = Path.Join(Path.GetTempPath(), "listenarr-startup-config-tests", Guid.NewGuid().ToString("N"));
            var file = Path.Join(root, "config", "config.json");
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            if (contents != null) await File.WriteAllTextAsync(file, contents);
            var paths = Mock.Of<IApplicationPathService>(service => service.ContentRootPath == root);
            try
            {
                await test(() => new StartupConfigService(
                    Microsoft.Extensions.Logging.Abstractions.NullLogger<StartupConfigService>.Instance, paths, new LocalFileSystem()), file);
            }
            finally
            {
                Directory.Delete(root, recursive: true);
            }
        }

        [Theory]
        [InlineData("true", true)]
        [InlineData("\"true\"", true)]
        [InlineData("1", true)]
        [InlineData("false", false)]
        public Task AuthenticationRequired_CanBeTypedWithOrWithoutQuotes(string value, bool expected) =>
            WithConfigAsync($"{{\"AuthenticationRequired\": {value}, \"ApiKey\": \"key\"}}", (open, _) =>
            {
                Assert.Equal(expected, open().IsAuthenticationRequired());
                return Task.CompletedTask;
            });

        [Fact]
        public Task ADamagedFileWithoutASpareCopyRequiresALogin() =>
            WithConfigAsync("{ \"AuthenticationRequired\": \"tr", (open, _) =>
            {
                Assert.True(open().IsAuthenticationRequired());
                return Task.CompletedTask;
            });

        [Fact]
        public Task ADamagedFileFallsBackToTheLastGoodCopy() =>
            WithConfigAsync("{\"AuthenticationRequired\": \"true\", \"ApiKey\": \"key\"}", async (open, file) =>
            {
                open();
                await File.WriteAllTextAsync(file, string.Empty);

                var service = open();

                Assert.True(service.IsAuthenticationRequired());
                Assert.Equal("key", service.GetConfig()!.ApiKey);
                Assert.Equal(string.Empty, await File.ReadAllTextAsync(file));
            });

        [Fact]
        public Task ANewInstallAnswersOnlyThisComputerAndAnOldOneKeepsWorking() =>
            WithConfigAsync(null, async (open, file) =>
            {
                var created = open();
                Assert.True(created.IsLocalOnly());

                // The settings page does not know this value, and leaving it out must not open the app up.
                await created.SaveAsync(new StartupConfig { AuthenticationRequired = "false", ApiKey = "key" });
                Assert.True(created.IsLocalOnly());

                await created.SaveAsync(new StartupConfig { AuthenticationRequired = "true", ApiKey = "key" });
                Assert.False(created.IsLocalOnly());

                await File.WriteAllTextAsync(file, "{\"AuthenticationRequired\": \"false\", \"ApiKey\": \"key\"}");
                Assert.False(open().IsLocalOnly());
            });

        [Fact]
        public async Task SaveAsync_PreservesAuthenticationRequired()
        {
            // arrange - isolate startup configuration from the shared test-runner
            // application directory, which can concurrently host runtime lock files.
            var baseDir = Path.Join(
                Path.GetTempPath(),
                "listenarr-startup-config-tests",
                Guid.NewGuid().ToString("N"));
            var cfgDir = Path.Join(baseDir, "config");

            using var loggerFactory = new LoggerFactory();
            var logger = loggerFactory.CreateLogger<StartupConfigService>();
            var pathServiceMock = new Moq.Mock<IApplicationPathService>();
            pathServiceMock.Setup(e => e.ContentRootPath).Returns(baseDir);

            try
            {
                if (Directory.Exists(cfgDir))
                {
                    Directory.Delete(cfgDir, recursive: true);
                }

                var svc = new StartupConfigService(logger, pathServiceMock.Object, new LocalFileSystem());

                // default config should exist and have false auth
                var original = svc.GetConfig();
                Assert.NotNull(original);
                Assert.Equal("false", original.AuthenticationRequired);

                // update port and also explicitly enable auth
                var modified = new StartupConfig
                {
                    AuthenticationRequired = "true",
                    Port = 12345,
                    ApiKey = original.ApiKey
                };

                await svc.SaveAsync(modified);

                // after saving, service config should reflect the new auth value and port
                var after = svc.GetConfig();
                Assert.NotNull(after);
                Assert.Equal("true", after.AuthenticationRequired);
                Assert.Equal(12345, after.Port);

                // the file on disk should also contain the updated auth flag
                var jsonPath = Path.Join(cfgDir, "config.json");
                Assert.True(File.Exists(jsonPath));
                var json = File.ReadAllText(jsonPath);
                Assert.Contains("\"AuthenticationRequired\": \"true\"", json);

                // now toggle back to false and save again
                var toggle = new StartupConfig
                {
                    AuthenticationRequired = "false",
                    Port = 54321,
                    ApiKey = after.ApiKey
                };

                await svc.SaveAsync(toggle);
                var after2 = svc.GetConfig();
                Assert.Equal("false", after2.AuthenticationRequired);
                Assert.Equal(54321, after2.Port);
                json = File.ReadAllText(jsonPath);
                Assert.Contains("\"AuthenticationRequired\": \"false\"", json);
            }
            finally
            {
                if (Directory.Exists(baseDir))
                    Directory.Delete(baseDir, recursive: true);
            }
        }
    }
}
