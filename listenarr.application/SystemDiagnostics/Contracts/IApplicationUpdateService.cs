namespace Listenarr.Application.SystemDiagnostics.Contracts;

/// <summary>What the Updates section in Settings shows.</summary>
public sealed record ApplicationUpdateStatus
{
    public required string CurrentVersion { get; init; }
    /// <summary>The number of the running build, or null when it was not made by this fork's build.</summary>
    public int? CurrentBuild { get; init; }
    /// <summary>The newest published build, or null until the first check.</summary>
    public int? LatestBuild { get; init; }
    public string? ReleaseUrl { get; init; }
    public bool UpdateAvailable { get; init; }
    /// <summary>False where Listenarr cannot replace its own files, such as in a container.</summary>
    public bool CanInstall { get; init; }
    public bool Automatic { get; init; }
    /// <summary>One of idle, downloading, waiting, installing and restarting.</summary>
    public required string State { get; init; }
    public required string Message { get; init; }
    public bool IsProblem { get; init; }
    public DateTime? LastCheckedAt { get; init; }
}

/// <summary>Finds new builds of this fork, and puts them in place of the running one.</summary>
public interface IApplicationUpdateService
{
    Task<ApplicationUpdateStatus> GetStatusAsync(CancellationToken cancellationToken = default);

    Task<ApplicationUpdateStatus> CheckAsync(CancellationToken cancellationToken = default);

    /// <summary>Asks for the newest build. It is installed as soon as no files are being moved or imported.</summary>
    Task<ApplicationUpdateStatus> RequestInstallAsync(CancellationToken cancellationToken = default);

    Task<ApplicationUpdateStatus> SetAutomaticAsync(bool automatic, CancellationToken cancellationToken = default);
}
