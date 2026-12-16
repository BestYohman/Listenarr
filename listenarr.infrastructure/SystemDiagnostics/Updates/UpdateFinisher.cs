using System.ComponentModel;
using System.Diagnostics;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>
/// The second half of an update. A copy of the old program waits for Listenarr to close, starts the new build,
/// and puts the old one back when the new one stops before it is ready.
/// </summary>
public static class UpdateFinisher
{
    private const string Argument = "--finish-update";
    private static readonly TimeSpan CloseTime = TimeSpan.FromMinutes(3);
    private static readonly TimeSpan StartTime = TimeSpan.FromMinutes(15);

    /// <summary>
    /// To be called before anything else at a start. Returns true when this process was only started to finish
    /// an update. Otherwise it first undoes an update that was cut off while files were being exchanged.
    /// </summary>
    public static bool TryRun(string[] args)
    {
        if (args is [Argument, var installFolder])
        {
            var folders = new UpdateFolders(installFolder);
            try
            {
                Finish(folders);
            }
            catch (Exception exception) when (exception is not (OutOfMemoryException or StackOverflowException))
            {
                WriteLog(folders, $"The update could not be finished: {exception}");
            }

            return true;
        }

        UndoInterrupted(new UpdateFolders(AppContext.BaseDirectory));
        return false;
    }

    public static void Launch(UpdateFolders folders)
    {
        var helper = Path.Join(folders.Helper, Path.GetFileName(folders.ReadPlan()!.Executable));
        using var process = Process.Start(new ProcessStartInfo(helper)
        {
            ArgumentList = { Argument, folders.Install },
            WorkingDirectory = folders.Helper,
            UseShellExecute = false,
            CreateNoWindow = true
        }) ?? throw new InvalidOperationException("The update could not be started.");
    }

    internal static void UndoInterrupted(UpdateFolders folders)
    {
        if (folders.ReadPlan() is not { State: UpdatePlan.Swapping } plan)
        {
            return;
        }

        using (var old = FindOldProcess(plan))
        {
            // Not cut off: another Listenarr in this folder is doing it right now.
            if (old != null)
            {
                return;
            }
        }

        try
        {
            UpdateFileSwap.Restore(folders, plan.Files);
            folders.WritePlan(plan with { State = UpdatePlan.Undone });
            WriteLog(folders, $"The update to build {plan.ToBuild} was cut off, so build {plan.FromBuild} was put back.");
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            WriteLog(folders, $"An update that was cut off could not be undone: {exception}");
        }
    }

    private static void Finish(UpdateFolders folders)
    {
        var plan = folders.ReadPlan() ?? throw new InvalidOperationException("There is no update to finish.");
        WaitForOldProcess(folders, plan);

        // A service manager may start it again by itself.
        Thread.Sleep(TimeSpan.FromSeconds(3));
        var app = FindRunning(plan) ?? Start(plan);
        WriteLog(folders, $"Started build {plan.ToBuild}.");
        var deadline = DateTime.UtcNow + StartTime;
        while (DateTime.UtcNow < deadline)
        {
            if (folders.ReadPlan()?.State == UpdatePlan.Started)
            {
                WriteLog(folders, $"Build {plan.ToBuild} is ready.");
                return;
            }

            if (app.HasExited)
            {
                GoBack(folders, plan);
                return;
            }

            Thread.Sleep(500);
        }

        // It still runs. A large library can take long, and stopping it now could do harm.
        WriteLog(folders, $"Build {plan.ToBuild} is taking long to start. It was left running.");
    }

    private static void GoBack(UpdateFolders folders, UpdatePlan plan)
    {
        WriteLog(folders, $"Build {plan.ToBuild} stopped before it was ready. Putting build {plan.FromBuild} back.");
        while (FindRunning(plan) is { } restarted)
        {
            restarted.Kill(entireProcessTree: true);
            restarted.WaitForExit(TimeSpan.FromSeconds(30));
        }

        UpdateFileSwap.Restore(folders, plan.Files);
        RestoreDatabase(plan);
        folders.WritePlan(plan with { State = UpdatePlan.Restored });
        if (FindRunning(plan) == null)
        {
            Start(plan);
        }

        WriteLog(folders, $"Started build {plan.FromBuild} again.");
    }

    /// <summary>The new build may have changed the database in a way the old one cannot read.</summary>
    internal static void RestoreDatabase(UpdatePlan plan)
    {
        if (plan.DatabasePath == null || plan.DatabaseBackup == null || !File.Exists(plan.DatabaseBackup))
        {
            return;
        }

        UpdateFileSwap.Retry(() => File.Copy(plan.DatabaseBackup, plan.DatabasePath, overwrite: true));
        foreach (var journal in new[] { plan.DatabasePath + "-wal", plan.DatabasePath + "-shm" })
        {
            UpdateFileSwap.Retry(() => File.Delete(journal));
        }
    }

    private static void WaitForOldProcess(UpdateFolders folders, UpdatePlan plan)
    {
        using var old = FindOldProcess(plan);
        if (old == null || old.WaitForExit(CloseTime))
        {
            return;
        }

        // It changes no files any more: the update holds the lock for that until it ends.
        WriteLog(folders, "Listenarr did not close in time, so it was stopped.");
        old.Kill();
        old.WaitForExit(TimeSpan.FromSeconds(30));
    }

    /// <summary>The Listenarr that began the update, or null once it has closed.</summary>
    private static Process? FindOldProcess(UpdatePlan plan)
    {
        Process? process = null;
        try
        {
            process = Process.GetProcessById(plan.ProcessId);
            if (!process.HasExited
                && Math.Abs((process.StartTime.ToUniversalTime() - plan.ProcessStartedAt).TotalSeconds) < 2)
            {
                return process;
            }
        }
        catch (Exception exception) when (exception is ArgumentException or InvalidOperationException or Win32Exception)
        {
            // Closed already, or its number now belongs to another program.
        }

        process?.Dispose();
        return null;
    }

    private static Process? FindRunning(UpdatePlan plan) =>
        Process.GetProcessesByName(Path.GetFileNameWithoutExtension(plan.Executable))
            .FirstOrDefault(process =>
            {
                try
                {
                    return process.Id != plan.ProcessId
                        && !process.HasExited
                        && plan.Executable.Equals(process.MainModule?.FileName, StringComparison.OrdinalIgnoreCase);
                }
                catch (Exception exception) when (exception is Win32Exception or InvalidOperationException)
                {
                    return false;
                }
            });

    private static Process Start(UpdatePlan plan)
    {
        var start = new ProcessStartInfo(plan.Executable)
        {
            WorkingDirectory = plan.WorkingDirectory ?? Path.GetDirectoryName(plan.Executable)!,
            // This gives it a window of its own, which this process does not have.
            UseShellExecute = !plan.HiddenWindow,
            CreateNoWindow = plan.HiddenWindow
        };
        foreach (var argument in plan.Arguments)
        {
            start.ArgumentList.Add(argument);
        }

        return Process.Start(start) ?? throw new InvalidOperationException("Listenarr could not be started.");
    }

    private static void WriteLog(UpdateFolders folders, string text)
    {
        try
        {
            Directory.CreateDirectory(folders.Root);
            File.AppendAllText(folders.Log, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss} {text}{Environment.NewLine}");
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            Console.Error.WriteLine(text);
        }
    }
}
