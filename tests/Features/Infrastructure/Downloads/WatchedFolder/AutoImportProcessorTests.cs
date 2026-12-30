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

using Listenarr.Infrastructure.Downloads.WatchedFolder;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Downloads.WatchedFolder;

[Trait("Name", nameof(AutoImportProcessorTests))]
[Trait("Category", "WatchedFolder")]
public sealed class AutoImportProcessorTests : BaseTests
{
    private const string Name = "Henri Charriere - Papillon (u505~14-64.22-m-chap)";

    private readonly ManualClock _clock = new();
    private readonly Mock<IMetadataService> _metadata = new();
    private readonly Mock<IAudiobookMetadataService> _records = new();
    private readonly Mock<ILibraryAddService> _adding = new();
    private readonly Mock<AudibleService> _audible = new(new HttpClient(), NullLogger<AudibleService>.Instance);
    private readonly List<LibraryAddOperationRequest> _added = [];
    private string _folder = string.Empty;

    [Fact]
    public async Task RunCycleAsync_AddsANewBookAndSendsItsFiles()
    {
        var processor = await StartAsync([Result("B000000001", "Papillon", "Henri Charriere", 505)], minutes: 505);
        AddFile(Name, "01.mp3");

        await RunUntilSettledAsync(processor);

        var request = Assert.Single(_added);
        Assert.Equal("B000000001", request.Metadata.Asin);
        Assert.False(request.Monitored);
        var download = Assert.Single(await _downloadRepository.GetAllAsync());
        Assert.Equal(Path.Join(_folder, Name), download.DownloadPath);
        Assert.Equal("Automatic import", download.GetMetadataString("Source"));
        Assert.Contains("Sent for import as Papillon", Assert.Single(processor.Report.Items).Message);
    }

    [Fact]
    public async Task RunCycleAsync_TakesAFileOnItsOwn()
    {
        var processor = await StartAsync([Result("B000000001", "Papillon", "Henri Charriere", 505)], minutes: 500);
        AddFile("Henri Charriere - Papillon.m4b");

        await RunUntilSettledAsync(processor);

        Assert.Equal(
            Path.Join(_folder, "Henri Charriere - Papillon.m4b"),
            Assert.Single(await _downloadRepository.GetAllAsync()).DownloadPath);
    }

    [Fact]
    public async Task RunCycleAsync_TakesTheRecordingWithTheSameLength()
    {
        var processor = await StartAsync(
            [
                Result("B000000001", "Papillon", "Henri Charriere", 505, "One Reader"),
                Result("B000000002", "Papillon", "Henri Charriere", 560, "Another Reader")
            ],
            minutes: 558);
        AddFile(Name, "01.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Equal("B000000002", Assert.Single(_added).Metadata.Asin);
    }

    [Theory]
    [InlineData("Papillon", "Someone Else", 505)]
    [InlineData("Papillon Returns", "Henri Charriere", 505)]
    [InlineData("Papillon", "Henri Charriere", 1500)]
    public async Task RunCycleAsync_AsksWhenItIsNotSure(string title, string author, int runtime)
    {
        var processor = await StartAsync([Result("B000000001", title, author, runtime)], minutes: 505);
        AddFile(Name, "01.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Empty(_added);
        Assert.Empty(await _downloadRepository.GetAllAsync());
        var item = Assert.Single(processor.Report.Items);
        Assert.NotNull(item.ChooseId);
        Assert.Equal("Papillon", item.Title);
        Assert.Equal("Henri Charriere", item.Author);
    }

    [Fact]
    public async Task RunCycleAsync_AsksWhichOfTwoAlikeRecordings()
    {
        var processor = await StartAsync(
            [
                Result("B000000001", "Papillon", "Henri Charriere", 505, "One Reader"),
                Result("B000000002", "Papillon", "Henri Charriere", 506, "Another Reader")
            ],
            minutes: 505);
        AddFile(Name, "01.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Empty(_added);
        Assert.Contains("more than one recording", Assert.Single(processor.Report.Items).Message);
    }

    [Fact]
    public async Task Choose_ImportsTheChosenBookAtTheNextCheck()
    {
        var processor = await StartAsync([], minutes: 505);
        _records.Setup(service => service.GetMetadataAsync("B000000009", "uk", true)).ReturnsAsync(new AudiobookMetadataEnvelope(
            new AudibleBookResponse
            {
                Asin = "B000000009",
                Title = "Papillon",
                LengthMinutes = 900
            },
            "Audible",
            string.Empty));
        AddFile("track", "01.mp3");
        await RunUntilSettledAsync(processor);
        var id = Assert.Single(processor.Report.Items).ChooseId!;

        Assert.False(processor.Choose("another", "B000000009", "uk"));
        Assert.True(processor.Choose(id, "b000000009", "uk"));
        await processor.RunCycleAsync(CancellationToken.None);

        Assert.Equal("uk", Assert.Single(_added).Metadata.Region);
        Assert.Single(await _downloadRepository.GetAllAsync());
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task RunCycleAsync_KnowsTheBooksInTheLibrary(bool hasFiles)
    {
        var processor = await StartAsync([], minutes: 505);
        var book = await _audiobookRepository.AddAsync(new AudiobookBuilder()
            .WithTitle("Papillon").WithAuthor("Henri Charriere").Build());
        if (hasFiles)
        {
            await _audiobookFileRepository.AddAsync(new AudiobookFile
            {
                AudiobookId = book.Id,
                Path = Path.Join(FileService.GetTempPath(), "have.m4b")
            });
        }

        AddFile(Name, "01.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Empty(_added);
        Assert.Equal(hasFiles ? 0 : 1, (await _downloadRepository.GetAllAsync()).Count());
        Assert.Contains(hasFiles ? "You already have" : "Sent for import", Assert.Single(processor.Report.Items).Message);
    }

    [Fact]
    public async Task RunCycleAsync_OneFailureDoesNotStopTheOthers()
    {
        var processor = await StartAsync([Result("B000000001", "Papillon", "Henri Charriere", 505)], minutes: 505);
        AddFile("A broken one", "00.mp3");
        AddFile(Name, "01.mp3");
        _metadata.Setup(service => service.ExtractFileMetadataAsync(It.Is<string>(path => path.EndsWith("00.mp3"))))
            .ThrowsAsync(new InvalidOperationException("unreadable"));

        await RunUntilSettledAsync(processor);

        Assert.Single(await _downloadRepository.GetAllAsync());
        Assert.Contains(processor.Report.Items, item => item.Message.Contains("Something went wrong", StringComparison.Ordinal));
    }

    private static AudibleSearchResult Result(string asin, string title, string author, int minutes, string narrator = "A Reader") => new()
    {
        Asin = asin,
        Title = title,
        Authors = [new AudibleAuthor { Name = author }],
        Narrators = [new AudibleNarrator { Name = narrator }],
        LengthMinutes = minutes
    };

    private async Task RunUntilSettledAsync(AutoImportProcessor processor)
    {
        await processor.RunCycleAsync(CancellationToken.None);
        _clock.Pass(AutoImportProcessor.Settled);
        await processor.RunCycleAsync(CancellationToken.None);
    }

    private async Task<AutoImportProcessor> StartAsync(List<AudibleSearchResult> results, int minutes)
    {
        _metadata.Setup(service => service.ExtractFileMetadataAsync(It.IsAny<string>()))
            .ReturnsAsync(new AudioMetadata { Duration = TimeSpan.FromMinutes(minutes) });
        _audible.Setup(service => service.SearchCatalogByTitleAndAuthorAsync(
                It.IsAny<string>(), It.IsAny<string>(), It.IsAny<int>(), It.IsAny<string>(), It.IsAny<string?>()))
            .ReturnsAsync(new AudibleSearchResponse { Results = results });
        _adding.Setup(service => service.AddToLibraryAsync(It.IsAny<LibraryAddOperationRequest>(), It.IsAny<CancellationToken>()))
            .Returns(async (LibraryAddOperationRequest request, CancellationToken _) =>
            {
                _added.Add(request);
                return new LibraryAddOperationResult
                {
                    Added = true,
                    Audiobook = await _audiobookRepository.AddAsync(request.Metadata.ToAudiobook())
                };
            });
        Init(services => services
            .WithSingleton<IMetadataService>(_metadata.Object)
            .WithSingleton<IAudiobookMetadataService>(_records.Object)
            .WithSingleton<ILibraryAddService>(_adding.Object)
            .WithSingleton<AudibleService>(_audible.Object));
        _folder = FileService.GetTempDirectory("auto-import");
        await _provider.GetRequiredService<IUpgradeSettingsStore>()
            .SaveAsync(new UpgradeSettings { AutoImportFolder = _folder });
        return new AutoImportProcessor(
            _provider.GetRequiredService<IServiceScopeFactory>(),
            _clock,
            NullLogger<AutoImportProcessor>.Instance);
    }

    private void AddFile(params string[] parts)
    {
        var path = Path.Join([_folder, .. parts]);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path, "audio");
    }

    private sealed class ManualClock : TimeProvider
    {
        private DateTimeOffset _now = new(2026, 12, 30, 12, 0, 0, TimeSpan.Zero);

        public void Pass(TimeSpan time) => _now += time;

        public override DateTimeOffset GetUtcNow() => _now;
    }
}
