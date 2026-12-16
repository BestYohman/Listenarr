using System.Text.Json;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>One program file that an update puts in, replaces or takes away.</summary>
public sealed record UpdateFile(string Path, bool Replaces, bool Removes);

/// <summary>
/// What an update does, kept on disk so that it can be finished or undone by another process, or after the
/// power went out in the middle of it.
/// </summary>
public sealed record UpdatePlan
{
    /// <summary>Files are being exchanged. Found at a start, the exchange was cut off.</summary>
    public const string Swapping = "swapping";
    /// <summary>The new files are in place, but the new build has not started yet.</summary>
    public const string Swapped = "swapped";
    /// <summary>The new build started.</summary>
    public const string Started = "started";
    /// <summary>The new build stopped before it was ready, so the old one was put back.</summary>
    public const string Restored = "restored";
    /// <summary>The exchange itself failed or was cut off, and was undone. It can be tried again.</summary>
    public const string Undone = "undone";

    public required int FromBuild { get; init; }
    public required int ToBuild { get; init; }
    public required string State { get; init; }
    public DateTime ChangedAt { get; init; } = DateTime.UtcNow;
    public IReadOnlyList<UpdateFile> Files { get; init; } = [];
    public string? DatabasePath { get; init; }
    public string? DatabaseBackup { get; init; }
    public required string Executable { get; init; }
    public IReadOnlyList<string> Arguments { get; init; } = [];
    public string? WorkingDirectory { get; init; }
    public int ProcessId { get; init; }
    public DateTime ProcessStartedAt { get; init; }
    public bool HiddenWindow { get; init; }
}

/// <summary>The <c>updates</c> folder next to the program. It is on the same drive, so files are only renamed.</summary>
public sealed class UpdateFolders(string installFolder)
{
    public const string FolderName = "updates";
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web) { WriteIndented = true };

    public string Install { get; } = Path.TrimEndingDirectorySeparator(Path.GetFullPath(installFolder));
    public string Root => Path.Join(Install, FolderName);
    public string Download => Path.Join(Root, "download.zip");
    public string New => Path.Join(Root, "new");
    public string Previous => Path.Join(Root, "previous");
    public string Helper => Path.Join(Root, "helper");
    public string Log => Path.Join(Root, "update.log");
    private string PlanPath => Path.Join(Root, "plan.json");

    public UpdatePlan? ReadPlan()
    {
        try
        {
            return File.Exists(PlanPath)
                ? JsonSerializer.Deserialize<UpdatePlan>(File.ReadAllText(PlanPath), JsonOptions)
                : null;
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException or JsonException)
        {
            return null;
        }
    }

    public UpdatePlan WritePlan(UpdatePlan plan)
    {
        var current = plan with { ChangedAt = DateTime.UtcNow };
        Directory.CreateDirectory(Root);
        var temporary = PlanPath + ".tmp";
        File.WriteAllText(temporary, JsonSerializer.Serialize(current, JsonOptions));
        UpdateFileSwap.Retry(() => File.Move(temporary, PlanPath, overwrite: true));
        return current;
    }

    /// <summary>Empties one of the folders above.</summary>
    public static void Clear(string folder)
    {
        if (Directory.Exists(folder))
        {
            UpdateFileSwap.Retry(() => Directory.Delete(folder, recursive: true));
        }
    }
}
