using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Infrastructure.Search.Providers.NzbKing;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.DependencyInjection.Extensions;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.DependencyInjection.Search;

internal static class AbookLinkRegistrationExtensions
{
    /// <summary>What was used of each site has to be counted in one place, whoever asks.</summary>
    public static IServiceCollection AddAbookLink(this IServiceCollection services)
    {
        services.TryAddSingleton(TimeProvider.System);
        services.AddSingleton(provider => new AbookLinkBudget(
            provider.GetRequiredService<TimeProvider>(),
            InConfig(provider, "abook-link.json"),
            provider.GetRequiredService<ILogger<AbookLinkBudget>>()));
        services.AddSingleton(provider => new AbookLinkNotFoundList(
            provider.GetRequiredService<TimeProvider>(),
            provider.GetRequiredService<ISecretProtector>(),
            InConfig(provider, "abook-link-not-found.dat"),
            provider.GetRequiredService<ILogger<AbookLinkNotFoundList>>()));
        services.AddSingleton(provider => new AbookLinkFirstList(
            InConfig(provider, "abook-link-first.json"),
            provider.GetRequiredService<ILogger<AbookLinkFirstList>>()));
        services.AddSingleton<AbookLinkSchedule>();
        services.AddSingleton(new AbookLinkPace(Task.Delay));
        services.AddSingleton<IAbookLinkStatus, AbookLinkStatus>();
        services.AddSingleton(provider => new NzbKingStore(
            provider.GetRequiredService<ISecretProtector>(),
            InConfig(provider, "nzbking.dat"),
            provider.GetRequiredService<ILogger<NzbKingStore>>()));
        services.AddSingleton<NzbKingClient>();
        services.AddSingleton<INzbKingAccount>(provider => provider.GetRequiredService<NzbKingClient>());
        services.AddScoped<AbookLinkErrand>();
        services.AddScoped<AbookLinkSwitch>();
        services.AddScoped<AbookLinkClient>();
        services.AddScoped<AbookLinkCatalogue>();
        services.AddScoped<IUsenetPostFinder, UsenetPostFinder>();
        return services;
    }

    private static string InConfig(IServiceProvider provider, string name) =>
        provider.GetRequiredService<IApplicationPathService>().ResolveFromConfig(name);
}
