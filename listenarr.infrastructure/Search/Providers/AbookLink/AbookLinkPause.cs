namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// Remembers across searches that books from abook.link cannot be had for now. Asking on would unlock one book
/// after another, or keep choosing releases that then fail over ones that can be downloaded.
/// </summary>
public sealed class AbookLinkPause(TimeProvider clock)
{
    private sealed record Pause(DateTimeOffset Until, string Reason);

    private static readonly TimeSpan OutageWait = TimeSpan.FromMinutes(30);
    private volatile Pause? _pause;

    /// <summary>Why nothing can be downloaded at the moment, or null.</summary>
    public string? Reason => _pause is { } pause && clock.GetUtcNow() < pause.Until ? pause.Reason : null;

    public void UnlockLimitReached(TimeSpan? wait, string reason) => Start(wait ?? TimeSpan.FromHours(1), reason);

    public void FilesCannotBeFound() => Start(
        OutageWait,
        "NZBIndex and Binsearch did not answer, so books from abook.link cannot be downloaded at the moment. Try again in half an hour.");

    // A short pause for an outage must not cut short a longer one for the daily unlock limit.
    private void Start(TimeSpan wait, string reason)
    {
        var until = clock.GetUtcNow() + wait;
        if (_pause is not { } current || clock.GetUtcNow() >= current.Until || until > current.Until)
        {
            _pause = new Pause(until, reason);
        }
    }
}

/// <summary>Keeps within the 60 requests a minute that abook.link allows, with some to spare.</summary>
public sealed class AbookLinkPace(TimeProvider clock)
{
    private const int MostPerMinute = 50;
    private static readonly TimeSpan Window = TimeSpan.FromMinutes(1);
    private readonly Queue<DateTimeOffset> _sent = new();
    private readonly Lock _gate = new();

    public async Task WaitForTurnAsync(CancellationToken cancellationToken)
    {
        while (TakeTurn() is { } wait)
        {
            await Task.Delay(wait, clock, cancellationToken);
        }
    }

    private TimeSpan? TakeTurn()
    {
        lock (_gate)
        {
            var now = clock.GetUtcNow();
            while (_sent.TryPeek(out var oldest) && now - oldest >= Window)
            {
                _sent.Dequeue();
            }

            if (_sent.Count >= MostPerMinute)
            {
                return Window - (now - _sent.Peek()) + TimeSpan.FromMilliseconds(50);
            }

            _sent.Enqueue(now);
            return null;
        }
    }
}
