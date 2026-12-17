namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

public sealed record AbookLinkPage(IReadOnlyList<AbookLinkRelease>? Items);

/// <summary>One release thread. Only a single release has <see cref="Details"/>.</summary>
public sealed record AbookLinkRelease(
    string? Id,
    string? Subject,
    string? CreatedAt,
    AbookLinkBook? Book,
    AbookLinkDetails? Details);

public sealed record AbookLinkBook(
    string? Title,
    string? Author,
    string? Narrator,
    string? Series,
    string? SeriesNumber,
    string? Year,
    string? Publisher,
    string? Duration,
    string? Abridged,
    string? Format);

public sealed record AbookLinkDetails(
    string? Narrator,
    string? Format,
    string? Duration,
    long? SizeBytes,
    string? Description);

/// <summary>What the forum only shows after a thanks. Neither value may reach a log.</summary>
public sealed record AbookLinkUnlock(string? SearchString, string? Password)
{
    public override string ToString() => nameof(AbookLinkUnlock);
}

/// <summary>Remembers across searches that no more books can be unlocked for now.</summary>
public sealed class AbookLinkUnlockLimit(TimeProvider clock)
{
    private long _until;

    public bool IsReached => clock.GetUtcNow().UtcTicks < Interlocked.Read(ref _until);

    public void Reached(TimeSpan? wait) =>
        Interlocked.Exchange(ref _until, (clock.GetUtcNow() + (wait ?? TimeSpan.FromHours(1))).UtcTicks);
}
