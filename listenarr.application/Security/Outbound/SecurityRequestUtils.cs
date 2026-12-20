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
using System.Security.Cryptography;
using System.Text;

namespace Listenarr.Application.Security.Outbound;

public static class SecurityRequestUtils
{
    public static bool IsLoopback(IPAddress ip)
    {
        if (ip.IsIPv4MappedToIPv6)
        {
            ip = ip.MapToIPv4();
        }

        return IPAddress.IsLoopback(ip);
    }

    public static string HashSecretForLog(string? secret, string prefix = "sha256")
    {
        if (string.IsNullOrWhiteSpace(secret))
        {
            return $"{prefix}:empty";
        }

        try
        {
            using var sha = SHA256.Create();
            var bytes = sha.ComputeHash(Encoding.UTF8.GetBytes(secret));
            var hex = Convert.ToHexString(bytes);
            return $"{prefix}:{hex[..12]}";
        }
        catch (CryptographicException)
        {
            return $"{prefix}:error";
        }
    }

    public static bool IsPrivateOrLoopback(IPAddress ip)
    {
        // "::ffff:192.168.1.1" is the same private address, wrapped for IPv6.
        if (ip.IsIPv4MappedToIPv6)
        {
            ip = ip.MapToIPv4();
        }

        if (IPAddress.IsLoopback(ip) || ip.Equals(IPAddress.IPv6Any) || ip.Equals(IPAddress.IPv6None))
        {
            return true;
        }

        if (ip.AddressFamily == System.Net.Sockets.AddressFamily.InterNetwork)
        {
            var b = ip.GetAddressBytes();
            if (b[0] == 0) return true; // 0.0.0.0/8 reaches this machine
            if (b[0] == 100 && (b[1] & 0xC0) == 64) return true; // 100.64.0.0/10, carrier-grade NAT
            if (b[0] == 10) return true;
            if (b[0] == 127) return true;
            if (b[0] == 169 && b[1] == 254) return true;
            if (b[0] == 172 && b[1] >= 16 && b[1] <= 31) return true;
            if (b[0] == 192 && b[1] == 168) return true;
            return false;
        }

        if (ip.AddressFamily == System.Net.Sockets.AddressFamily.InterNetworkV6)
        {
            if (ip.IsIPv6LinkLocal || ip.IsIPv6SiteLocal) return true;
            var b = ip.GetAddressBytes();
            if (b.Length > 0 && (b[0] & 0xFE) == 0xFC) return true; // fc00::/7
            return false;
        }

        return false;
    }
}
