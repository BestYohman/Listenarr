using System.Text.Json;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>Decides when to look for a new build and when to install it, and keeps what the page shows.</summary>
public sealed class ApplicationUpdateService(
    UpdateEnvironment environment,
    IForkReleaseSource source,
    IUpdateInstaller installer,
    IApplicationPathService paths,
    TimeProvider clock,
    ILogger<ApplicationUpdateService> logger) : IApplicationUpdateService
{
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web) { WriteIndented = true };
    private static readonly TimeSpan CheckInterval = TimeSpan.FromHours(24);
    private static readonly TimeSpan RetryInterval = TimeSpan.FromHours(6);
    private readonly UpdateFolders _folders = new(environment.InstallFolder);
    private readonly SemaphoreSlim _checks = new(1, 1);
    private readonly SemaphoreSlim _wake = new(0, 1);
    private readonly object _sync = new();
    private ForkRelease? _latest;
    private DateTimeOffset? _checkedAt;
    private DateTimeOffset _nextCheck;
    private DateTimeOffset _retryAt;
    private int? _stagedBuild;
    private bool _installRequested;
    private string _state = "idle";
    private string? _message;
    private bool _isProblem;

    private sealed record Settings(bool Automatic = true);

    private string SettingsPath => paths.ResolveFromConfig("updates.json");

    private bool UpdateAvailable => environment.Build is { } build && _latest?.Build > build;

    /// <summary>The build that was put in and did not start. It is not tried again by itself.</summary>
    private int? FailedBuild => _folders.ReadPlan() is { State: UpdatePlan.Restored } plan ? plan.ToBuild : null;

    public async Task<ApplicationUpdateStatus> GetStatusAsync(CancellationToken cancellationToken = default)
    {
        var settings = await ReadSettingsAsync(cancellationToken);
        var plan = _folders.ReadPlan();
        lock (_sync)
        {
            var (message, problem) = _message != null ? (_message, _isProblem) : Describe(plan, settings.Automatic);
            return new ApplicationUpdateStatus
            {
                CurrentVersion = environment.Version,
                CurrentBuild = environment.Build,
                LatestBuild = _latest?.Build,
                ReleaseUrl = _latest is { } latest ? ForkReleaseSource.PageUrl(latest.Build) : null,
                UpdateAvailable = UpdateAvailable,
                CanInstall = environment.CanInstall,
                Automatic = settings.Automatic,
                State = _state,
                Message = message,
                IsProblem = problem,
                LastCheckedAt = _checkedAt?.UtcDateTime
            };
        }
    }

    public async Task<ApplicationUpdateStatus> CheckAsync(CancellationToken cancellationToken = default)
    {
        await _checks.WaitAsync(cancellationToken);
        try
        {
            var latest = await source.FindNewestAsync(cancellationToken);
            lock (_sync)
            {
                _latest = latest;
                _checkedAt = clock.GetUtcNow();
                _nextCheck = clock.GetUtcNow() + CheckInterval;
                if (_state == "idle")
                {
                    _message = null;
                }
            }
        }
        catch (Exception exception) when (
            exception is HttpRequestException or JsonException
            || exception is OperationCanceledException && !cancellationToken.IsCancellationRequested)
        {
            logger.LogWarning(exception, "Could not look for a new build");
            lock (_sync)
            {
                _nextCheck = clock.GetUtcNow() + RetryInterval;
                if (_state == "idle")
                {
                    _message = "GitHub could not be reached, so Listenarr does not know if there is a new build.";
                    _isProblem = true;
                }
            }
        }
        finally
        {
            _checks.Release();
        }

        return await GetStatusAsync(cancellationToken);
    }

    public async Task<ApplicationUpdateStatus> RequestInstallAsync(CancellationToken cancellationToken = default)
    {
        if (environment.CanInstall)
        {
            lock (_sync)
            {
                if (_state == "idle" && UpdateAvailable)
                {
                    _installRequested = true;
                    Show("downloading", $"Downloading build {_latest!.Build}.");
                }
            }

            Wake();
        }

        return await GetStatusAsync(cancellationToken);
    }

    public async Task<ApplicationUpdateStatus> SetAutomaticAsync(
        bool automatic,
        CancellationToken cancellationToken = default)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(SettingsPath)!);
        var temporary = SettingsPath + ".tmp";
        await File.WriteAllTextAsync(
            temporary, JsonSerializer.Serialize(new Settings(automatic), JsonOptions), cancellationToken);
        File.Move(temporary, SettingsPath, overwrite: true);
        Wake();
        return await GetStatusAsync(cancellationToken);
    }

    /// <summary>Tells the helper that this build started, so that it does not put the old one back.</summary>
    public void ConfirmStarted()
    {
        if (_folders.ReadPlan() is not { State: UpdatePlan.Swapped } plan || plan.ToBuild != environment.Build)
        {
            return;
        }

        try
        {
            _folders.WritePlan(plan with { State = UpdatePlan.Started });
            logger.LogInformation("Updated from build {From} to build {To}", plan.FromBuild, plan.ToBuild);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning(exception, "Could not record that build {To} started", plan.ToBuild);
        }
    }

    /// <summary>Does what is due. Returns how long to wait before the next time, or null when Listenarr restarts.</summary>
    public async Task<TimeSpan?> RunOnceAsync(CancellationToken cancellationToken)
    {
        if (clock.GetUtcNow() >= _nextCheck)
        {
            await CheckAsync(cancellationToken);
        }

        ForkRelease? release;
        bool requested;
        lock (_sync)
        {
            release = UpdateAvailable ? _latest : null;
            requested = _installRequested;
        }

        var wanted = release != null
            && (requested
                || (await ReadSettingsAsync(cancellationToken)).Automatic
                    && clock.GetUtcNow() >= _retryAt
                    && release.Build != FailedBuild);
        if (!wanted)
        {
            lock (_sync)
            {
                _installRequested = false;
                Show("idle", _state == "idle" ? _message : null, _state == "idle" && _isProblem);
            }

            return TimeSpan.FromMinutes(10);
        }

        try
        {
            if (_stagedBuild != release!.Build)
            {
                ShowLocked("downloading", $"Downloading build {release.Build}.");
                _stagedBuild = null;
                await installer.StageAsync(release, cancellationToken);
                _stagedBuild = release.Build;
            }

            // While it waits, every attempt would be read out again.
            if (_state != "waiting")
            {
                ShowLocked("installing", $"Installing build {release.Build}.");
            }

            if (await installer.InstallAsync(release, cancellationToken) is { } work)
            {
                ShowLocked(
                    "waiting",
                    $"Build {release.Build} is ready. It is installed as soon as Listenarr has finished its work: {work}.");
                return TimeSpan.FromSeconds(20);
            }

            logger.LogInformation("Restarting to update to build {Build}", release.Build);
            ShowLocked("restarting", $"Restarting with build {release.Build}. This can take a few minutes.");
            return null;
        }
        catch (Exception exception) when (
            exception is not (OutOfMemoryException or StackOverflowException)
            && !cancellationToken.IsCancellationRequested)
        {
            logger.LogWarning(exception, "Could not install build {Build}", release!.Build);
            _stagedBuild = null;
            _retryAt = clock.GetUtcNow() + RetryInterval;
            lock (_sync)
            {
                _installRequested = false;
                Show("idle", $"Build {release.Build} could not be installed. {Explain(exception)}", problem: true);
            }

            return TimeSpan.FromMinutes(10);
        }
    }

    /// <summary>Waits for the given time, or until somebody asks for something on the page.</summary>
    public Task WaitAsync(TimeSpan time, CancellationToken cancellationToken) =>
        _wake.WaitAsync(time, cancellationToken);

    private void Wake()
    {
        lock (_sync)
        {
            if (_wake.CurrentCount == 0)
            {
                _wake.Release();
            }
        }
    }

    private void ShowLocked(string state, string message)
    {
        lock (_sync)
        {
            Show(state, message);
        }
    }

    private void Show(string state, string? message, bool problem = false) =>
        (_state, _message, _isProblem) = (state, message, problem);

    private (string Message, bool IsProblem) Describe(UpdatePlan? plan, bool automatic)
    {
        if (environment.Build is not { } build)
        {
            return ("This copy was not made by this fork's build, so it cannot be compared with the published builds.", false);
        }

        if (plan is { State: UpdatePlan.Restored } && plan.FromBuild == build)
        {
            return ($"Build {plan.ToBuild} did not start, so build {build} was put back. "
                + "It is not tried again by itself. The next build will be.", true);
        }

        if (UpdateAvailable)
        {
            return !environment.CanInstall
                ? ($"Build {_latest!.Build} is available. This copy cannot install it by itself.", false)
                : automatic
                    ? ($"Build {_latest!.Build} is available. It will be installed soon.", false)
                    : ($"Build {_latest!.Build} is available.", false);
        }

        var updated = plan is { State: UpdatePlan.Started } && plan.ToBuild == build
            ? $" It was updated from build {plan.FromBuild} on {plan.ChangedAt.ToLocalTime():d MMMM yyyy}."
            : string.Empty;
        return _checkedAt == null
            ? ($"Build {build} is running.{updated}", false)
            : ($"Build {build} is the newest.{updated}", false);
    }

    private static string Explain(Exception exception) => exception switch
    {
        InvalidDataException => exception.Message,
        HttpRequestException or OperationCanceledException => "The download from GitHub failed.",
        UnauthorizedAccessException => "Listenarr is not allowed to change the files in its own folder.",
        IOException => exception.Message,
        _ => "The log says why."
    };

    private async Task<Settings> ReadSettingsAsync(CancellationToken cancellationToken)
    {
        try
        {
            return File.Exists(SettingsPath)
                ? JsonSerializer.Deserialize<Settings>(
                    await File.ReadAllTextAsync(SettingsPath, cancellationToken), JsonOptions) ?? new Settings()
                : new Settings();
        }
        catch (Exception exception) when (exception is JsonException or IOException or UnauthorizedAccessException)
        {
            // Somebody may have turned it off, so an unreadable file must not turn it on.
            logger.LogWarning(exception, "Could not read the update settings; updates are not installed by themselves");
            return new Settings(Automatic: false);
        }
    }
}
