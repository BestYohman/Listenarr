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
using Listenarr.Api.Middleware;
using Listenarr.Tests.Common;
using Microsoft.AspNetCore.Http;

namespace Listenarr.Tests.Features.Api.Middleware
{
    [Trait("Name", nameof(LocalOnlyMiddlewareTests))]
    [Trait("Category", "Security")]
    public sealed class LocalOnlyMiddlewareTests : BaseTests
    {
        [Theory]
        [InlineData(true, "127.0.0.1", "127.0.0.1", true)]
        [InlineData(true, "::1", "::1", true)]
        [InlineData(true, "192.168.1.10", "192.168.1.10", true)]
        [InlineData(true, null, null, true)]
        [InlineData(true, "192.168.1.50", "192.168.1.50", false)]
        [InlineData(true, "192.168.1.50", "127.0.0.1", false)]
        [InlineData(true, "127.0.0.1", "203.0.113.9", false)]
        [InlineData(false, "192.168.1.50", "192.168.1.50", true)]
        public async Task OnlyThisComputerGetsInUntilALoginIsSet(bool localOnly, string? connected, string? claimed, bool allowed)
        {
            var reached = false;
            var middleware = new LocalOnlyMiddleware(
                _ => { reached = true; return Task.CompletedTask; },
                Mock.Of<IStartupConfigService>(config => config.IsLocalOnly() == localOnly));
            var context = new DefaultHttpContext();
            context.Response.Body = new MemoryStream();
            context.Connection.LocalIpAddress = IPAddress.Parse("192.168.1.10");
            context.Connection.RemoteIpAddress = connected == null ? null : IPAddress.Parse(connected);

            await LocalOnlyMiddleware.RememberOriginAsync(context, next =>
            {
                // A proxy header is applied between the two.
                next.Connection.RemoteIpAddress = claimed == null ? null : IPAddress.Parse(claimed);
                return middleware.InvokeAsync(next);
            });

            Assert.Equal(allowed, reached);
            Assert.Equal(allowed ? StatusCodes.Status200OK : StatusCodes.Status403Forbidden, context.Response.StatusCode);
        }

        [Theory]
        [InlineData("localhost:4545", null, null, true)]
        [InlineData("127.0.0.1:4545", null, null, true)]
        [InlineData("[::1]:4545", null, null, true)]
        [InlineData("localhost", "X-Forwarded-For", "127.0.0.1", true)]
        [InlineData("localhost", "X-Forwarded-For", "203.0.113.9, 127.0.0.1", false)]
        [InlineData("localhost", "CF-Connecting-IP", "203.0.113.9", false)]
        [InlineData("localhost", "Forwarded", "for=203.0.113.9", false)]
        [InlineData("localhost", "X-Forwarded-For", "127.0.0.1:51234", true)]
        [InlineData("books.example.com:4545", null, null, false)]
        [InlineData("{pc}:4545", null, null, true)]
        [InlineData("{pc}.tail1234.ts.net:4545", null, null, true)]
        [InlineData("{pc}.example.com:4545", null, null, false)]
        public async Task AVisitorCannotPassForThisComputer(string host, string? header, string? value, bool allowed)
        {
            var reached = false;
            var middleware = new LocalOnlyMiddleware(
                _ => { reached = true; return Task.CompletedTask; },
                Mock.Of<IStartupConfigService>(config => config.IsLocalOnly()));
            var context = new DefaultHttpContext();
            context.Response.Body = new MemoryStream();
            context.Connection.RemoteIpAddress = IPAddress.Loopback;
            context.Request.Host = new HostString(host.Replace("{pc}", Environment.MachineName, StringComparison.Ordinal));
            if (header != null)
            {
                context.Request.Headers[header] = value;
            }

            await LocalOnlyMiddleware.RememberOriginAsync(context, middleware.InvokeAsync);

            Assert.Equal(allowed, reached);
        }
    }
}
