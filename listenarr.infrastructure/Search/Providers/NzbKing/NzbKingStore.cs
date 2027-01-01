using System.Text.Json;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.NzbKing;

/// <summary>The user's account at NZBKing, and what was used of it.</summary>
internal sealed record NzbKingState
{
    public string FeedKey { get; init; } = string.Empty;
    public string UserName { get; init; } = string.Empty;
    public string Password { get; init; } = string.Empty;
    public string Cookie { get; init; } = string.Empty;

    /// <summary>How many searches the key had left at <see cref="SearchesAt"/>. It gets one more every hour.</summary>
    public double Searches { get; init; } = NzbKingClient.MostSearches;
    public DateTimeOffset? SearchesAt { get; init; }
    public bool KeyRefused { get; init; }
    public bool SignInRefused { get; init; }
    public DateTimeOffset? PausedUntil { get; init; }
    public string? PausedBecause { get; init; }
    public List<DateTimeOffset> Searched { get; init; } = [];
    public List<DateTimeOffset> Downloads { get; init; } = [];

    public bool IsSetUp => FeedKey.Length > 0 && UserName.Length > 0 && Password.Length > 0;
}

/// <summary>Keeps <see cref="NzbKingState"/> encrypted in the config folder.</summary>
public sealed class NzbKingStore(ISecretProtector secrets, string? file, ILogger<NzbKingStore> logger)
{
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web);
    private readonly Lock _gate = new();
    private NzbKingState? _state;

    internal NzbKingState State
    {
        get
        {
            lock (_gate)
            {
                return _state ??= Load();
            }
        }
    }

    internal NzbKingState Update(Func<NzbKingState, NzbKingState> change)
    {
        lock (_gate)
        {
            _state = change(_state ??= Load());
            Save(_state);
            return _state;
        }
    }

    private NzbKingState Load()
    {
        if (file == null || !File.Exists(file))
        {
            return new NzbKingState();
        }

        try
        {
            return JsonSerializer.Deserialize<NzbKingState>(secrets.Unprotect(File.ReadAllText(file)), JsonOptions) ?? new NzbKingState();
        }
        catch (Exception exception) when (exception is not (OutOfMemoryException or StackOverflowException))
        {
            logger.LogWarning("Could not read the NZBKing account, so it has to be entered again: {Failure}", exception.GetType().Name);
            return new NzbKingState();
        }
    }

    private void Save(NzbKingState state)
    {
        if (file == null)
        {
            return;
        }

        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            File.WriteAllText(file, secrets.Protect(JsonSerializer.Serialize(state, JsonOptions)));
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning("Could not save the NZBKing account: {Failure}", exception.GetType().Name);
        }
    }
}
