namespace Listenarr.Application.Search.Contracts;

/// <summary>Checks an abook.link key without using one of its daily unlocks.</summary>
public interface IAbookLinkConnectionTester
{
    /// <summary>What is wrong with the key, for the user to read, or null when it can search and unlock.</summary>
    Task<string?> FindProblemAsync(string? apiKey, CancellationToken cancellationToken = default);
}
