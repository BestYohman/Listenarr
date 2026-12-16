/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 */
using Listenarr.Infrastructure.Persistence;
using Listenarr.Infrastructure.Persistence.Repositories;
using Listenarr.Infrastructure.SystemDiagnostics.Updates;
using Microsoft.Extensions.DependencyInjection;

namespace Listenarr.Infrastructure.DependencyInjection.SystemDiagnostics;

internal static class SystemDiagnosticRegistrationExtensions
{
    public static IServiceCollection AddSystemDiagnosticServices(this IServiceCollection services)
    {
        services.AddSingleton<IAppMetricsService, MeterAppMetricsService>();
        services.AddSingleton<IProcessRunner, SystemProcessRunner>();
        services.AddScoped<IProcessExecutionStore, ProcessExecutionStore>();
        services.AddSingleton<IDiskSpaceProbe, DiskSpaceProbe>();
        services.AddScoped<ISystemService, SystemService>();
        services.AddScoped<ISystemReadinessService, SystemReadinessService>();
        services.AddSingleton(provider =>
            UpdateEnvironment.Detect(provider.GetRequiredService<IHostEnvironment>()));
        services.AddSingleton<IForkReleaseSource, ForkReleaseSource>();
        services.AddSingleton<UpdateReadiness>();
        services.AddSingleton<IUpdateInstaller, UpdateInstaller>();
        services.AddSingleton<ApplicationUpdateService>();
        services.AddSingleton<IApplicationUpdateService>(provider =>
            provider.GetRequiredService<ApplicationUpdateService>());
        return services;
    }

    public static IServiceCollection AddSystemDiagnosticInfrastructure(
        this IServiceCollection services,
        string? contentRootPath)
    {
        services.AddScoped<IProcessExecutionLogRepository, EfProcessExecutionLogRepository>();
        services.AddSingleton<IApplicationPathService>(_ => new ApplicationPathService(contentRootPath));
        services.AddScoped<IApplicationVersionService, ApplicationVersionService>();
        return services;
    }
}
