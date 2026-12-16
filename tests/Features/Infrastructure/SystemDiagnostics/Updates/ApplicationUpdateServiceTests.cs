using Listenarr.Infrastructure.SystemDiagnostics.Updates;
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.SystemDiagnostics.Updates;

[Trait("Name", nameof(ApplicationUpdateServiceTests))]
[Trait("Category", "SystemDiagnostics")]
public sealed class ApplicationUpdateServiceTests : BaseTests
{
    private readonly Mock<IForkReleaseSource> _source = new();
    private readonly Mock<IUpdateInstaller> _installer = new();
    private readonly string _install;

    public ApplicationUpdateServiceTests()
    {
        _install = FileService.GetTempDirectory("update-service");
        Publish(31);
    }

    [Fact]
    public async Task RunOnceAsync_NewBuild_IsInstalledOnceNoFilesAreBeingChanged()
    {
        _installer.SetupSequence(installer => installer.InstallAsync(It.IsAny<ForkRelease>(), It.IsAny<CancellationToken>()))
            .ReturnsAsync("a book is being moved")
            .ReturnsAsync((string?)null);
        var service = CreateService();

        Assert.NotNull(await service.RunOnceAsync(CancellationToken.None));
        var waiting = await service.GetStatusAsync();
        Assert.Equal("waiting", waiting.State);
        Assert.Contains("a book is being moved", waiting.Message, StringComparison.Ordinal);

        Assert.Null(await service.RunOnceAsync(CancellationToken.None));
        Assert.Equal("restarting", (await service.GetStatusAsync()).State);
        _installer.Verify(
            installer => installer.StageAsync(It.IsAny<ForkRelease>(), It.IsAny<CancellationToken>()), Times.Once);
    }

    [Theory]
    [InlineData(30)]
    [InlineData(29)]
    public async Task RunOnceAsync_SameOrOlderBuild_ChangesNothing(int published)
    {
        Publish(published);
        var service = CreateService();

        await service.RunOnceAsync(CancellationToken.None);

        Assert.False((await service.GetStatusAsync()).UpdateAvailable);
        _installer.VerifyNoOtherCalls();
    }

    [Fact]
    public async Task RunOnceAsync_AutomaticTurnedOff_InstallsOnlyWhenAsked()
    {
        var service = CreateService();
        Assert.False((await service.SetAutomaticAsync(false)).Automatic);

        await service.RunOnceAsync(CancellationToken.None);
        var status = await CreateService().CheckAsync();
        Assert.False(status.Automatic);
        Assert.True(status.UpdateAvailable);
        _installer.VerifyNoOtherCalls();

        Assert.Equal("downloading", (await service.RequestInstallAsync()).State);
        Assert.Null(await service.RunOnceAsync(CancellationToken.None));
    }

    [Fact]
    public async Task RunOnceAsync_BuildThatDidNotStart_IsNotTriedAgainByItself()
    {
        new UpdateFolders(_install).WritePlan(new UpdatePlan
        {
            FromBuild = 30,
            ToBuild = 31,
            State = UpdatePlan.Restored,
            Executable = "Listenarr.Api.exe"
        });
        var service = CreateService();

        await service.RunOnceAsync(CancellationToken.None);
        var status = await service.GetStatusAsync();
        Assert.True(status.IsProblem);
        Assert.Contains("did not start", status.Message, StringComparison.Ordinal);
        _installer.VerifyNoOtherCalls();

        Publish(32);
        await service.CheckAsync();
        Assert.Null(await service.RunOnceAsync(CancellationToken.None));
    }

    [Fact]
    public async Task RunOnceAsync_DownloadFails_SaysSoAndWaitsBeforeItTriesAgain()
    {
        _installer.Setup(installer => installer.StageAsync(It.IsAny<ForkRelease>(), It.IsAny<CancellationToken>()))
            .ThrowsAsync(new HttpRequestException("offline"));
        var service = CreateService();

        await service.RunOnceAsync(CancellationToken.None);
        await service.RunOnceAsync(CancellationToken.None);

        var status = await service.GetStatusAsync();
        Assert.Equal("idle", status.State);
        Assert.True(status.IsProblem);
        Assert.Contains("The download from GitHub failed", status.Message, StringComparison.Ordinal);
        _installer.Verify(
            installer => installer.StageAsync(It.IsAny<ForkRelease>(), It.IsAny<CancellationToken>()), Times.Once);
    }

    [Fact]
    public async Task ConfirmStarted_TellsTheHelperThatTheNewBuildRuns()
    {
        var folders = new UpdateFolders(_install);
        folders.WritePlan(new UpdatePlan
        {
            FromBuild = 29,
            ToBuild = 30,
            State = UpdatePlan.Swapped,
            Executable = "Listenarr.Api.exe"
        });
        var service = CreateService();

        service.ConfirmStarted();

        Assert.Equal(UpdatePlan.Started, folders.ReadPlan()!.State);
        Assert.Contains("updated from build 29", (await service.GetStatusAsync()).Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task RequestInstallAsync_CopyThatCannotReplaceItself_DoesNothing()
    {
        var service = CreateService(canInstall: false);
        await service.CheckAsync();

        var status = await service.RequestInstallAsync();

        Assert.Equal("idle", status.State);
        Assert.False(status.CanInstall);
        Assert.True(status.UpdateAvailable);
    }

    private void Publish(int build) =>
        _source.Setup(source => source.FindNewestAsync(It.IsAny<CancellationToken>()))
            .ReturnsAsync(new ForkRelease(build, 1, null));

    private ApplicationUpdateService CreateService(bool canInstall = true) => new(
        new UpdateEnvironment(
            _install, Path.Join(_install, "Listenarr.Api.exe"), "1.11.5-upgrades.30", 30, canInstall),
        _source.Object,
        _installer.Object,
        _applicationPathService,
        TimeProvider.System,
        NullLogger<ApplicationUpdateService>.Instance);
}
