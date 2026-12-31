using System.Net;
using System.Net.Http.Headers;
using System.Net.Http.Json;
using System.Text.Json;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

public enum AbookLinkProblem { KeyRefused, TooManyRequests, UnlockLimit, ReleaseGone, Unreachable, HeldBack }

/// <summary>abook.link did not do what was asked. The message is meant for the user.</summary>
public sealed class AbookLinkException(
    AbookLinkProblem problem,
    string message,
    TimeSpan? retryAfter = null,
    Exception? innerException = null) : Exception(message, innerException)
{
    public AbookLinkProblem Problem { get; } = problem;
    public TimeSpan? RetryAfter { get; } = retryAfter;
}

/// <summary>The developer API of abook.link. The key only ever goes to that site.</summary>
public sealed class AbookLinkClient(
    IHttpClientFactory clients,
    AbookLinkBudget budget,
    AbookLinkSwitch power) : IAbookLinkConnectionTester
{
    public const string Implementation = "AbookLink";
    public const string HttpClientName = "abook-link";
    public const string SiteUrl = "https://abook.link";
    private const string ApiUrl = SiteUrl + "/api/abook/v1";
    private const string UnlockScope = "releases:unlock";

    public async Task<IReadOnlyList<AbookLinkRelease>> SearchAsync(
        string? key,
        string words,
        CancellationToken cancellationToken)
    {
        // The site matches at most 120 characters, and every word has to be in the title.
        var query = words.Length <= 120 ? words : words[..(words.LastIndexOf(' ', 120) is > 0 and var end ? end : 120)];
        var page = await SendAsync<AbookLinkPage>(
            AbookLinkRequest.Lookup, HttpMethod.Get, $"/books?limit=50&q={Uri.EscapeDataString(query)}", key, cancellationToken);
        return page.Items ?? [];
    }

    public Task<AbookLinkRelease> GetAsync(string? key, long id, CancellationToken cancellationToken) =>
        SendAsync<AbookLinkRelease>(AbookLinkRequest.Lookup, HttpMethod.Get, $"/books/{id}", key, cancellationToken);

    /// <summary>Thanks the release in the user's name, which counts toward a daily limit.</summary>
    public Task<AbookLinkUnlock> UnlockAsync(string? key, long id, CancellationToken cancellationToken) =>
        SendAsync<AbookLinkUnlock>(AbookLinkRequest.Unlock, HttpMethod.Post, $"/books/{id}/unlock", key, cancellationToken);

    public async Task<string?> FindProblemAsync(string? apiKey, CancellationToken cancellationToken = default)
    {
        try
        {
            var capabilities = await SendAsync<JsonElement>(
                AbookLinkRequest.Check, HttpMethod.Get, "/capabilities", apiKey, cancellationToken);
            return capabilities.ValueKind == JsonValueKind.Object
                && capabilities.TryGetProperty("scopes", out var scopes)
                && scopes.ValueKind == JsonValueKind.Array
                && !scopes.EnumerateArray().Any(scope =>
                    scope.ValueKind == JsonValueKind.String && scope.ValueEquals(UnlockScope))
                    ? "This key can look books up but not unlock them. Make a key of the kind \"Look up and unlock\"."
                    : null;
        }
        catch (AbookLinkException exception)
        {
            return exception.Message;
        }
    }

    private async Task<T> SendAsync<T>(
        AbookLinkRequest kind,
        HttpMethod method,
        string path,
        string? key,
        CancellationToken cancellationToken)
    {
        if (string.IsNullOrWhiteSpace(key) || key.Trim().Any(character => character is < '!' or > '~'))
        {
            throw new AbookLinkException(AbookLinkProblem.KeyRefused, "Enter your abook.link API key.");
        }

        budget.Take(kind);
        try
        {
            var answer = await SendOnceAsync<T>(method, path, key, cancellationToken);
            budget.Answered();
            return answer;
        }
        catch (AbookLinkException exception)
        {
            if (budget.Refused(exception, kind) is { } reason)
            {
                await power.TurnOffAsync(reason);
            }

            throw;
        }
    }

    private async Task<T> SendOnceAsync<T>(
        HttpMethod method,
        string path,
        string key,
        CancellationToken cancellationToken)
    {
        try
        {
            using var client = clients.CreateClient(HttpClientName);
            using var request = new HttpRequestMessage(method, ApiUrl + path);
            request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", key.Trim());
            using var response = await client.SendAsync(request, cancellationToken);
            if (!response.IsSuccessStatusCode)
            {
                throw await ReadProblemAsync(response, cancellationToken);
            }

            return await response.Content.ReadFromJsonAsync<T>(cancellationToken)
                ?? throw new JsonException("The answer was empty.");
        }
        catch (Exception exception) when (
            exception is HttpRequestException or JsonException
            || exception is OperationCanceledException && !cancellationToken.IsCancellationRequested)
        {
            throw new AbookLinkException(
                AbookLinkProblem.Unreachable,
                "abook.link could not be reached, or gave an answer Listenarr does not understand.",
                innerException: exception);
        }
    }

    private static async Task<AbookLinkException> ReadProblemAsync(
        HttpResponseMessage response,
        CancellationToken cancellationToken)
    {
        var code = await ReadCodeAsync(response, cancellationToken);
        var retry = response.Headers.RetryAfter;
        var wait = retry?.Delta ?? (retry?.Date is { } date && date > DateTimeOffset.UtcNow ? date - DateTimeOffset.UtcNow : null);
        return (response.StatusCode, code) switch
        {
            (HttpStatusCode.TooManyRequests, "unlock_limit") => new(
                AbookLinkProblem.UnlockLimit,
                $"You have reached abook.link's daily limit for unlocking books. Try again {AbookLinkBudget.InWords(wait)}.",
                wait),
            (HttpStatusCode.TooManyRequests, _) => new(
                AbookLinkProblem.TooManyRequests,
                $"abook.link asks Listenarr to slow down. Try again {AbookLinkBudget.InWords(wait)}.",
                wait),
            (HttpStatusCode.Unauthorized, _) => new(
                AbookLinkProblem.KeyRefused,
                "abook.link does not accept your API key. It may have expired or been revoked. Make a new one there and enter it in the indexer."),
            (_, "insufficient_scope") => new(
                AbookLinkProblem.KeyRefused,
                "Your abook.link API key cannot unlock books. Make a key of the kind \"Look up and unlock\"."),
            (_, "thanks_forbidden") or (_, "no_release") or (HttpStatusCode.NotFound, _) => new(
                AbookLinkProblem.ReleaseGone,
                "abook.link has no download for this release that your account can unlock."),
            (HttpStatusCode.Forbidden, _) => new(
                AbookLinkProblem.KeyRefused,
                "abook.link does not give your account access at the moment."),
            _ => new(
                AbookLinkProblem.Unreachable,
                $"abook.link answered with an error ({(int)response.StatusCode}). Try again later.")
        };
    }

    private static async Task<string?> ReadCodeAsync(HttpResponseMessage response, CancellationToken cancellationToken)
    {
        try
        {
            var body = await response.Content.ReadFromJsonAsync<JsonElement>(cancellationToken);
            return body.ValueKind == JsonValueKind.Object
                && body.TryGetProperty("error", out var error)
                && error.ValueKind == JsonValueKind.Object
                && error.TryGetProperty("code", out var code)
                    ? code.ToString()
                    : null;
        }
        catch (JsonException)
        {
            return null;
        }
    }
}
