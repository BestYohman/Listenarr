/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 */
using System.Net;
using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Infrastructure.Search.Providers.NzbKing;
using Listenarr.Infrastructure.SystemDiagnostics.Updates;
using Microsoft.Extensions.Configuration;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Options;

namespace Listenarr.Infrastructure.DependencyInjection.Platform;

internal static class PlatformRegistrationExtensions
{
    public static IServiceCollection AddPlatformHttpClients(
        this IServiceCollection services,
        IConfiguration configuration)
    {
        services.AddHttpClient("default")
            .ConfigureHttpClient((provider, client) =>
                client.Timeout = TimeSpan.FromSeconds(
                    provider.GetRequiredService<IOptions<ExternalRequestOptions>>().Value.TimeoutSeconds))
            .ConfigurePrimaryHttpMessageHandler(CreateExternalHandler);
        services.AddTransient(provider =>
            provider.GetRequiredService<IHttpClientFactory>().CreateClient("default"));
        services.AddHttpClient("us")
            .ConfigureHttpClient((provider, client) =>
                client.Timeout = TimeSpan.FromSeconds(
                    provider.GetRequiredService<IOptions<ExternalRequestOptions>>().Value.TimeoutSeconds))
            .ConfigurePrimaryHttpMessageHandler(CreateExternalHandler);
        // Both answer within seconds, and a search in the app waits for them.
        foreach (var name in new[] { AbookLinkClient.HttpClientName, UsenetPostFinder.HttpClientName })
        {
            services.AddHttpClient(name)
                .ConfigureHttpClient(client =>
                {
                    client.Timeout = TimeSpan.FromSeconds(30);
                    client.MaxResponseContentBufferSize = 100 * 1024 * 1024;
                    client.DefaultRequestHeaders.UserAgent.ParseAdd("Listenarr/1.0");
                })
                .ConfigurePrimaryHttpMessageHandler(CreateExternalHandler);
        }

        // Keeps its own session, and must not follow a redirect with the key or the session to another site.
        services.AddHttpClient(NzbKingClient.HttpClientName)
            .ConfigureHttpClient(client =>
            {
                client.Timeout = TimeSpan.FromSeconds(60);
                client.MaxResponseContentBufferSize = 100 * 1024 * 1024;
                client.DefaultRequestHeaders.UserAgent.ParseAdd("Listenarr/1.0");
            })
            .ConfigurePrimaryHttpMessageHandler(() =>
            {
                var handler = CreateExternalHandler();
                handler.AllowAutoRedirect = false;
                handler.UseCookies = false;
                return handler;
            });

        // A build is a large download, so each request sets a limit of its own.
        services.AddHttpClient(ForkReleaseSource.HttpClientName)
            .ConfigureHttpClient(client =>
            {
                client.Timeout = Timeout.InfiniteTimeSpan;
                client.DefaultRequestHeaders.UserAgent.ParseAdd("Listenarr-Fork-Updates");
            })
            .ConfigurePrimaryHttpMessageHandler(CreateExternalHandler);
        return services;
    }

    public static IServiceCollection AddPlatformAdapters(this IServiceCollection services)
    {
        services.AddSingleton<IFileStorage, FileStorage>();
        services.AddSingleton<IFileSystem, LocalFileSystem>();
        services.AddSingleton<IFileSystemSemanticsResolver, FileSystemSemanticsResolver>();
        services.AddSingleton<IFileSystemVolumeResolver, FileSystemVolumeResolver>();
        return services;
    }

    internal static HttpClientHandler CreateExternalHandler() =>
        new()
        {
            AutomaticDecompression = DecompressionMethods.All,
            UseProxy = false
        };
}
