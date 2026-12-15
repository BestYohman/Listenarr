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

namespace Listenarr.Api.Middleware
{
    /// <summary>
    /// Until a login is set up, a new install answers only the computer it runs on. Without this, anyone
    /// on the same network could read its keys and delete books.
    /// </summary>
    public sealed class LocalOnlyMiddleware(RequestDelegate next, IStartupConfigService startupConfig)
    {
        private const string Message =
            "Listenarr has no login yet, so it can only be opened on the computer it runs on. "
            + "Open it there, turn on the login in Settings, and then use it from this device.";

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
                    await context.Response.WriteAsJsonAsync(new { message = Message });
                }
                else
                {
                    context.Response.ContentType = "text/html; charset=utf-8";
                    await context.Response.WriteAsync(
                        $"<!DOCTYPE html><html lang=\"en\"><head><title>Listenarr</title></head><body><h1>Listenarr</h1><p>{Message}</p></body></html>");
                }
                return;
            }

            await next(context);
        }

        private static readonly object OriginKey = new();
        private static readonly object ForwardedKey = new();
        private static readonly string[] VisitorHeaders = ["X-Forwarded-For", "X-Real-IP", "CF-Connecting-IP", "True-Client-IP"];
        private static readonly string[] HomeSuffixes = [".local", ".lan", ".home", ".home.arpa", ".internal"];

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
                    .Any(visitor => !IPAddress.TryParse(visitor, out var address) || !IsThisComputer(address, context))
                || !NamesThisComputer(context.Request.Host.Host);
            return next(context);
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

            var name = Environment.MachineName;
            return string.Equals(host, name, StringComparison.OrdinalIgnoreCase)
                || HomeSuffixes.Any(suffix => string.Equals(host, name + suffix, StringComparison.OrdinalIgnoreCase));
        }

        // No address at all means the request never crossed a network.
        private static bool IsThisComputer(IPAddress? address, HttpContext context) =>
            address == null
            || IPAddress.IsLoopback(address)
            || address.Equals(context.Connection.LocalIpAddress);
    }
}
