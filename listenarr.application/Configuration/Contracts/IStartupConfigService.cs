
namespace Listenarr.Application.Configuration.Contracts
{
    public interface IStartupConfigService
    {
        StartupConfig? GetConfig();
        bool IsAuthenticationRequired();

        /// <summary>Whether other devices are refused because no login has been set up.</summary>
        bool IsLocalOnly() => false;
        string GetEffectiveApiVersion(string? requestedApiVersion = null);
        string NormalizeApiVersion(string? configuredApiVersion, string? requestedApiVersion = null);
        Task ReloadAsync();
        Task SaveAsync(StartupConfig config);
    }
}
