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
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Listenarr.Domain.Configuration
{
    public class StartupConfig
    {
        // Minimal set of keys from the user's requested config.json. Keep names flexible.
        public string? LogLevel { get; set; }
        public bool? EnableSsl { get; set; }
        public int? Port { get; set; }
        public int? SslPort { get; set; }
        public string? UrlBase { get; set; }
        public string? BindAddress { get; set; }
        public string? ApiKey { get; set; }
        public string? UpdateMechanism { get; set; }
        public bool? LaunchBrowser { get; set; }
        public string? Branch { get; set; }
        public string? InstanceName { get; set; }
        public int? SyslogPort { get; set; }
        public bool? AnalyticsEnabled { get; set; }
        public string? ApiVersion { get; set; }

        // This is the new flag the user asked for. Accept both boolean or string-like values via JSON.
        [JsonPropertyName("AuthenticationRequired")]
        [JsonConverter(typeof(TextOrBooleanConverter))]
        public string? AuthenticationRequired { get; set; }

        /// <summary>
        /// Whether other devices may use Listenarr while no login is required. New installs say no.
        /// Missing means the install is older than this setting, and keeps working as it did.
        /// </summary>
        public bool? AllowNetworkAccessWithoutLogin { get; set; }

        public string? SslCertPath { get; set; }
        public string? SslCertPassword { get; set; }

        // FFmpeg/ffprobe installer configuration
        public FfmpegConfig? Ffmpeg { get; set; }

        public bool IsAuthenticationEnabled()
        {
            var value = AuthenticationRequired;
            if (string.IsNullOrWhiteSpace(value))
            {
                return false;
            }

            if (bool.TryParse(value, out var parsed))
            {
                return parsed;
            }

            // A word that is not understood must not open the app up.
            return value.Trim().ToLowerInvariant() is not ("disabled" or "disable" or "false" or "no" or "none" or "off" or "0");
        }

        /// <summary>Whether only the computer Listenarr runs on may use it.</summary>
        public bool IsLocalOnly() => !IsAuthenticationEnabled() && AllowNetworkAccessWithoutLogin == false;

        /// <summary>Accepts true as well as "true", because both are natural to type in a settings file.</summary>
        private sealed class TextOrBooleanConverter : JsonConverter<string?>
        {
            public override string? Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) =>
                reader.TokenType switch
                {
                    JsonTokenType.True => "true",
                    JsonTokenType.False => "false",
                    JsonTokenType.Number => reader.TryGetInt64(out var number) && number != 0 ? "true" : "false",
                    JsonTokenType.Null => null,
                    _ => reader.GetString()
                };

            public override void Write(Utf8JsonWriter writer, string? value, JsonSerializerOptions options) =>
                writer.WriteStringValue(value);
        }
    }
}
