using System.Diagnostics;
using System.IO.Compression;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>Unpacks a downloaded build, and refuses one that is not complete or not what it says it is.</summary>
public static class UpdatePackage
{
    private static readonly string[] UserFolders = ["config", UpdateFolders.FolderName];

    public static void Extract(string package, string folder, string executableName, int build)
    {
        UpdateFolders.Clear(folder);
        using (var archive = ZipFile.OpenRead(package))
        {
            // The program never ships these, and they hold what must survive an update.
            if (archive.Entries.Any(entry => UserFolders.Contains(
                entry.FullName.Split('/', '\\')[0], StringComparer.OrdinalIgnoreCase)))
            {
                throw new InvalidDataException("The new build holds files that would replace your settings.");
            }

            archive.ExtractToDirectory(folder);
        }

        var executable = Path.Join(folder, executableName);
        if (!File.Exists(executable) || !File.Exists(Path.Join(folder, "wwwroot", "index.html")))
        {
            throw new InvalidDataException("The new build is not complete.");
        }

        var version = OperatingSystem.IsWindows() ? FileVersionInfo.GetVersionInfo(executable).ProductVersion : null;
        if (UpdateEnvironment.ReadBuild(version) is { } found && found != build)
        {
            throw new InvalidDataException($"The download for build {build} holds build {found}.");
        }
    }
}
