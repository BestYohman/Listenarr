using System.Diagnostics;
using Listenarr.Infrastructure.Persistence;
using Microsoft.Data.Sqlite;
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

public interface IUpdateInstaller
{
    /// <summary>Downloads, checks and unpacks a build. Nothing that is in use changes.</summary>
    Task StageAsync(ForkRelease release, CancellationToken cancellationToken);

    /// <summary>
    /// Puts an unpacked build in place and restarts Listenarr. Returns null when it did, or else what has to
    /// finish first.
    /// </summary>
    Task<string?> InstallAsync(ForkRelease release, CancellationToken cancellationToken);
}

/// <summary>The first half of an update, done by the running program. <see cref="UpdateFinisher"/> does the rest.</summary>
public sealed class UpdateInstaller(
    UpdateEnvironment environment,
    IForkReleaseSource source,
    UpdateReadiness readiness,
    IFilesystemMutationCoordinator mutations,
    IDbContextFactory<ListenArrDbContext> contexts,
    IHostApplicationLifetime lifetime) : IUpdateInstaller
{
    private const long RoomNeeded = 1024L * 1024 * 1024;
    private static readonly TimeSpan LockTime = TimeSpan.FromSeconds(10);
    private readonly UpdateFolders _folders = new(environment.InstallFolder);

    private string ExecutableName => Path.GetFileName(environment.Executable);

    public async Task StageAsync(ForkRelease release, CancellationToken cancellationToken)
    {
        Directory.CreateDirectory(_folders.Root);
        if (new DriveInfo(Path.GetPathRoot(_folders.Root)!).AvailableFreeSpace < RoomNeeded)
        {
            throw new IOException("The drive Listenarr is on needs 1 GB of free space for an update.");
        }

        try
        {
            await source.DownloadAsync(release, _folders.Download, cancellationToken);
            UpdatePackage.Extract(_folders.Download, _folders.New, ExecutableName, release.Build);
        }
        finally
        {
            File.Delete(_folders.Download);
        }
    }

    public async Task<string?> InstallAsync(ForkRelease release, CancellationToken cancellationToken)
    {
        var outcome = new TaskCompletionSource<string?>(TaskCreationOptions.RunContinuationsAsynchronously);
        _ = HoldFileChangesAsync(release, outcome, cancellationToken);
        return await outcome.Task;
    }

    /// <summary>
    /// Every move, import, rename and delete takes the same lock. It is held from here until the program ends,
    /// so none of them can be cut off by the restart.
    /// </summary>
    private async Task HoldFileChangesAsync(
        ForkRelease release,
        TaskCompletionSource<string?> outcome,
        CancellationToken cancellationToken)
    {
        using var waiting = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        waiting.CancelAfter(LockTime);
        try
        {
            await mutations.ExecuteExclusiveAsync(
                async _ =>
                {
                    if (await readiness.FindWorkAsync(cancellationToken) is { } work)
                    {
                        outcome.TrySetResult(work);
                        return;
                    }

                    await ExchangeAsync(release, cancellationToken);
                    outcome.TrySetResult(null);
                    lifetime.StopApplication();
                    await WaitUntilStoppedAsync();
                },
                waiting.Token);
        }
        catch (OperationCanceledException) when (!cancellationToken.IsCancellationRequested)
        {
            outcome.TrySetResult("files are being changed");
        }
        catch (Exception exception) when (exception is not (OutOfMemoryException or StackOverflowException))
        {
            outcome.TrySetException(exception);
        }
    }

    private async Task ExchangeAsync(ForkRelease release, CancellationToken cancellationToken)
    {
        using var process = Process.GetCurrentProcess();
        UpdateFolders.Clear(_folders.Previous);
        UpdateFolders.Clear(_folders.Helper);
        Directory.CreateDirectory(_folders.Helper);
        File.Copy(environment.Executable, Path.Join(_folders.Helper, ExecutableName));
        var (database, backup) = await BackUpDatabaseAsync(cancellationToken);
        var plan = _folders.WritePlan(new UpdatePlan
        {
            FromBuild = environment.Build ?? 0,
            ToBuild = release.Build,
            State = UpdatePlan.Swapping,
            Files = UpdateFileSwap.Compare(_folders, ExecutableName),
            DatabasePath = database,
            DatabaseBackup = backup,
            Executable = environment.Executable,
            Arguments = [.. Environment.GetCommandLineArgs().Skip(1)],
            WorkingDirectory = Environment.CurrentDirectory,
            ProcessId = process.Id,
            ProcessStartedAt = process.StartTime.ToUniversalTime(),
            HiddenWindow = UpdateEnvironment.HasHiddenWindow()
        });
        try
        {
            UpdateFileSwap.Swap(_folders, plan.Files);
            _folders.WritePlan(plan with { State = UpdatePlan.Swapped });
            UpdateFinisher.Launch(_folders);
        }
        catch
        {
            UpdateFileSwap.Restore(_folders, plan.Files);
            _folders.WritePlan(plan with { State = UpdatePlan.Undone });
            throw;
        }
    }

    /// <summary>The old build may not be able to read the database once the new one has been at it.</summary>
    private async Task<(string? Database, string? Backup)> BackUpDatabaseAsync(CancellationToken cancellationToken)
    {
        await using var db = await contexts.CreateDbContextAsync(cancellationToken);
        await db.Database.OpenConnectionAsync(cancellationToken);
        if (db.Database.GetDbConnection() is not SqliteConnection connection || !File.Exists(connection.DataSource))
        {
            return (null, null);
        }

        var database = Path.GetFullPath(connection.DataSource);
        var backup = Path.ChangeExtension(database, ".before-update.db");
        File.Delete(backup);
        await using var target = new SqliteConnection(
            new SqliteConnectionStringBuilder { DataSource = backup, Pooling = false }.ToString());
        await target.OpenAsync(cancellationToken);
        connection.BackupDatabase(target);
        return (database, backup);
    }

    private async Task WaitUntilStoppedAsync()
    {
        try
        {
            await Task.Delay(Timeout.Infinite, lifetime.ApplicationStopped);
        }
        catch (OperationCanceledException)
        {
            // The program is closing.
        }
    }
}
