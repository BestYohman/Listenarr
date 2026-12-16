namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>
/// Exchanges the program's files for those of a new build by renaming them, which Windows allows even while
/// the program runs. The old ones are kept, so the exchange can be undone.
/// </summary>
public static class UpdateFileSwap
{
    private const string WebFolder = "wwwroot";
    private const int Attempts = 20;
    private static readonly TimeSpan KeepWebFiles = TimeSpan.FromDays(60);

    /// <summary>Lists what has to change. Files that are the same in both builds are left alone.</summary>
    public static IReadOnlyList<UpdateFile> Compare(UpdateFolders folders, string executableName)
    {
        var fresh = RelativeFiles(folders.New).ToList();
        var known = fresh.ToHashSet(StringComparer.OrdinalIgnoreCase);
        var changes = fresh
            .Select(path => (path, replaces: File.Exists(Path.Join(folders.Install, path))))
            .Where(file => !file.replaces
                || !HaveSameContent(Path.Join(folders.New, file.path), Path.Join(folders.Install, file.path)))
            .Select(file => new UpdateFile(file.path, file.replaces, Removes: false));

        // The web page's files carry a new name in every build, so the old ones would pile up. Recent ones stay
        // for browsers that still have the old page. Nothing else is taken away: the user may keep files of
        // their own next to the program.
        var oldest = DateTime.UtcNow - KeepWebFiles;
        var leftovers = RelativeFiles(Path.Join(folders.Install, WebFolder))
            .Select(path => Path.Join(WebFolder, path))
            .Where(path => !known.Contains(path)
                && File.GetLastWriteTimeUtc(Path.Join(folders.Install, path)) < oldest)
            .Select(path => new UpdateFile(path, Replaces: false, Removes: true));

        // The program itself comes last. Until then, a start finds the old one, which undoes the rest.
        return [.. changes.Concat(leftovers)
            .OrderBy(file => file.Path.Equals(executableName, StringComparison.OrdinalIgnoreCase))];
    }

    public static void Swap(UpdateFolders folders, IReadOnlyList<UpdateFile> files)
    {
        foreach (var file in files)
        {
            var target = Path.Join(folders.Install, file.Path);
            if (File.Exists(target))
            {
                Move(target, Path.Join(folders.Previous, file.Path));
            }

            if (!file.Removes)
            {
                Move(Path.Join(folders.New, file.Path), target);
            }
        }
    }

    /// <summary>Puts the old files back. It can be repeated, and it can start halfway through a swap.</summary>
    public static void Restore(UpdateFolders folders, IReadOnlyList<UpdateFile> files)
    {
        foreach (var file in files.Reverse())
        {
            var target = Path.Join(folders.Install, file.Path);
            var previous = Path.Join(folders.Previous, file.Path);
            var fresh = Path.Join(folders.New, file.Path);
            if (File.Exists(previous))
            {
                if (File.Exists(target))
                {
                    Move(target, fresh);
                }

                Move(previous, target);
            }
            else if (!file.Replaces && !file.Removes && File.Exists(target) && !File.Exists(fresh))
            {
                Move(target, fresh);
            }
        }
    }

    /// <summary>A virus scanner or a page that is being served can hold a file for a moment.</summary>
    public static void Retry(Action action)
    {
        for (var attempt = 1; ; attempt++)
        {
            try
            {
                action();
                return;
            }
            catch (Exception exception) when (
                attempt < Attempts
                && exception is (IOException or UnauthorizedAccessException)
                && exception is not (FileNotFoundException or DirectoryNotFoundException))
            {
                Thread.Sleep(500);
            }
        }
    }

    private static void Move(string source, string target)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(target)!);
        Retry(() => File.Move(source, target, overwrite: true));
    }

    private static IEnumerable<string> RelativeFiles(string folder) =>
        Directory.Exists(folder)
            ? Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories)
                .Select(path => Path.GetRelativePath(folder, path))
            : [];

    private static bool HaveSameContent(string first, string second)
    {
        if (new FileInfo(first).Length != new FileInfo(second).Length)
        {
            return false;
        }

        using var left = File.OpenRead(first);
        using var right = new FileStream(second, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        var leftBuffer = new byte[81920];
        var rightBuffer = new byte[81920];
        while (true)
        {
            var count = left.ReadAtLeast(leftBuffer, leftBuffer.Length, throwOnEndOfStream: false);
            var other = right.ReadAtLeast(rightBuffer, rightBuffer.Length, throwOnEndOfStream: false);
            if (count != other || !leftBuffer.AsSpan(0, count).SequenceEqual(rightBuffer.AsSpan(0, other)))
            {
                return false;
            }

            if (count == 0)
            {
                return true;
            }
        }
    }
}
