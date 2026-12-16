using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>Runs <see cref="ApplicationUpdateService"/>, where Listenarr can replace its own files.</summary>
public sealed class UpdateBackgroundService(
    UpdateEnvironment environment,
    ApplicationUpdateService updates,
    IHostApplicationLifetime lifetime,
    ILogger<UpdateBackgroundService> logger) : BackgroundService
{
    protected override async Task ExecuteAsync(CancellationToken stoppingToken)
    {
        if (!environment.CanInstall)
        {
            return;
        }

        using var started = lifetime.ApplicationStarted.Register(updates.ConfirmStarted);
        TimeSpan? wait = TimeSpan.FromMinutes(2);
        while (wait.HasValue && !stoppingToken.IsCancellationRequested)
        {
            try
            {
                await updates.WaitAsync(wait.Value, stoppingToken);
                wait = await updates.RunOnceAsync(stoppingToken);
            }
            catch (OperationCanceledException) when (stoppingToken.IsCancellationRequested)
            {
                return;
            }
            catch (Exception exception) when (exception is not (OutOfMemoryException or StackOverflowException))
            {
                logger.LogWarning(exception, "Could not look after updates; trying again later");
                wait = TimeSpan.FromMinutes(10);
            }
        }
    }
}
