/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program. If not, see <https://www.gnu.org/licenses/>.
 */
using System.Net;
using System.Net.NetworkInformation;

namespace Listenarr.Api.Middleware
{
    /// <summary>
    /// Until a login is set up, a new install answers only the computer it runs on. Without this, anyone
    /// on the same network could read its keys and delete books.
    /// </summary>
    public sealed class LocalOnlyMiddleware(RequestDelegate next, IStartupConfigService startupConfig)
    {
        private static string Message(HttpContext context) =>
            "Listenarr has no login yet, so it can only be opened on the computer it runs on. "
            + $"Open it there as http://localhost:{context.Connection.LocalPort}, turn on the login in Settings, and then use any address or device.";

        public async Task InvokeAsync(HttpContext context)
        {
            var connectedFrom = context.Items[OriginKey] as IPAddress;
            if (startupConfig.IsLocalOnly()
                && !(IsThisComputer(connectedFrom, context)
                    && IsThisComputer(context.Connection.RemoteIpAddress, context)
                    && context.Items[ForwardedKey] is not true
                    && NamesThisComputer(context.Request.Host.Host)))
            {
                context.Response.StatusCode = StatusCodes.Status403Forbidden;
                if (context.Request.Path.StartsWithSegments("/api", StringComparison.OrdinalIgnoreCase))
                {
                    await context.Response.WriteAsJsonAsync(new { message = Message(context) });
                }
                else
                {
                    context.Response.ContentType = "text/html; charset=utf-8";
                    await context.Response.WriteAsync(
                        $"<!DOCTYPE html><html lang=\"en\"><head><title>Listenarr</title></head><body><h1>Listenarr</h1><p>{Message(context)}</p></body></html>");
                }
                return;
            }

            await next(context);
        }

        private static readonly object OriginKey = new();
        private static readonly object ForwardedKey = new();
        private static readonly string[] VisitorHeaders = ["X-Forwarded-For", "X-Real-IP", "CF-Connecting-IP", "True-Client-IP"];
        private static readonly string[] HomeSuffixes = [".local", ".lan", ".home", ".home.arpa", ".internal", ".ts.net"];

        /// <summary>
        /// Note who connected before any proxy header is applied. Such a header can be written by the
        /// visitor, so it may only make a request look further away, never closer.
        /// </summary>
        public static Task RememberOriginAsync(HttpContext context, RequestDelegate next)
        {
            context.Items[OriginKey] = context.Connection.RemoteIpAddress;
            // With two proxies in a row, only the nearest one is undone and it is on this computer too.
            context.Items[ForwardedKey] = context.Request.Headers.ContainsKey("Forwarded")
                || VisitorHeaders
                    .SelectMany(header => context.Request.Headers[header])
                    .SelectMany(value => (value ?? string.Empty).Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
                    .Any(visitor => !IPEndPoint.TryParse(visitor, out var address) || !IsThisComputer(address.Address, context))
                || !NamesThisComputer(context.Request.Host.Host);
            return next(context);
        }

        // Windows shortens a long computer name in one of the two.
        private static readonly Lazy<HashSet<string>> OwnNames = new(() => new(
            [Environment.MachineName, Dns.GetHostName().Split('.')[0]], StringComparer.OrdinalIgnoreCase));

        // The endings used at home and by Tailscale, and those of the networks this computer is on.
        private static IEnumerable<string> OwnSuffixes()
        {
            try
            {
                return HomeSuffixes.Concat(NetworkInterface.GetAllNetworkInterfaces()
                    .Select(adapter => adapter.GetIPProperties().DnsSuffix)
                    .Where(suffix => !string.IsNullOrWhiteSpace(suffix))
                    .Select(suffix => "." + suffix.Trim('.')));
            }
            catch (Exception exception) when (exception is NetworkInformationException or PlatformNotSupportedException)
            {
                return HomeSuffixes;
            }
        }

        /// <summary>
        /// A web page can make its own address lead to this computer and so reach Listenarr through the
        /// visitor's browser. The browser still sends the page's name, which an address typed here never has.
        /// </summary>
        private static bool NamesThisComputer(string? host)
        {
            if (string.IsNullOrEmpty(host)
                || string.Equals(host, "localhost", StringComparison.OrdinalIgnoreCase)
                || IPAddress.TryParse(host.Trim('[', ']'), out _))
            {
                return true;
            }

            var dot = host.IndexOf('.', StringComparison.Ordinal);
            var name = dot < 0 ? host : host[..dot];
            return OwnNames.Value.Contains(name)
                && (dot < 0 || OwnSuffixes().Any(suffix => host.EndsWith(suffix, StringComparison.OrdinalIgnoreCase)));
        }

        // No address at all means the request never crossed a network.
        private static bool IsThisComputer(IPAddress? address, HttpContext context) =>
            address == null
            || IPAddress.IsLoopback(address)
            || address.Equals(context.Connection.LocalIpAddress);
    }
}
