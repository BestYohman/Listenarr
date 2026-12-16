using System.Security.Cryptography;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Library.Moving;

internal sealed partial class AudiobookUnlockService
{
    /// <summary>
    /// Makes sure the file the library lists is at <paramref name="home"/>, bringing it back from where the
    /// interrupted operation put it, and notes every other copy. Only a copy that was compared with the
    /// listed file is called extra.
    /// </summary>
    private async Task SettleFileAsync(
        string home,
        IReadOnlyCollection<string> elsewhere,
        long length,
        string? sha256,
        UnlockOutcome outcome,
        CancellationToken cancellationToken)
    {
        var copies = elsewhere
            .Where(path => !PathComparer.Equals(Path.GetFullPath(path), Path.GetFullPath(home)) && File.Exists(path))
            .ToList();
        try
        {
            if (File.Exists(home))
            {
                if (copies.Count > 0)
                {
                    await SortCopiesAsync(home, copies, length, sha256, outcome, cancellationToken);
                }

                return;
            }

            foreach (var copy in copies)
            {
                if (await MatchesAsync(copy, length, sha256, cancellationToken))
                {
                    await BringBackAsync(copy, home, cancellationToken);
                    outcome.Restored++;
                    copies.RemoveAll(path => !File.Exists(path));
                    await SortCopiesAsync(home, copies, length, sha256, outcome, cancellationToken);
                    return;
                }
            }

            outcome.Missing++;
            AddExisting(outcome.Check, copies);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning(
                exception,
                "Could not settle {File} while unlocking its audiobook",
                LogRedaction.SanitizeFilePath(home));
            outcome.Failures.Add(home);
        }
    }

    private async Task SortCopiesAsync(
        string home,
        IEnumerable<string> copies,
        long length,
        string? sha256,
        UnlockOutcome outcome,
        CancellationToken cancellationToken)
    {
        // Without a recorded hash the listed file itself is the measure.
        var expected = string.IsNullOrWhiteSpace(sha256) ? await HashAsync(home, cancellationToken) : sha256;
        var homeIsSound = await MatchesAsync(home, length, expected, cancellationToken);
        foreach (var copy in copies)
        {
            if (homeIsSound && await MatchesAsync(copy, length, expected, cancellationToken))
            {
                AddExisting(outcome.Left, [copy]);
            }
            else if (homeIsSound && await IsUnfinishedCopyAsync(home, copy, cancellationToken))
            {
                // Everything in it is also in the listed file. Left there, it would stop the next move.
                File.Delete(copy);
            }
            else
            {
                AddExisting(outcome.Check, [copy]);
            }
        }
    }

    /// <summary>
    /// On one drive the file is renamed. From another drive it is copied, checked and only then given its
    /// name, and the original is kept.
    /// </summary>
    private static async Task BringBackAsync(string copy, string home, CancellationToken cancellationToken)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(home)!);
        if (PathComparer.Equals(VolumeOf(copy), VolumeOf(home)))
        {
            File.Move(copy, home, overwrite: false);
            return;
        }

        var partial = $"{home}.{Guid.NewGuid():N}.part";
        try
        {
            string written;
            await using (var source = OpenSharedRead(copy))
            await using (var target = new FileStream(partial, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                await source.CopyToAsync(target, 1024 * 1024, cancellationToken);
                target.Flush(flushToDisk: true);
                source.Position = 0;
                written = Convert.ToHexString(await SHA256.HashDataAsync(source, cancellationToken));
            }

            if (!string.Equals(await HashAsync(partial, cancellationToken), written, StringComparison.Ordinal))
            {
                throw new IOException("The copy that was brought back does not match its original.");
            }

            File.Move(partial, home, overwrite: false);
        }
        finally
        {
            File.Delete(partial);
        }
    }

    private static string VolumeOf(string path)
    {
        var root = Path.GetPathRoot(Path.GetFullPath(path)) ?? string.Empty;
        return OperatingSystem.IsWindows()
            ? root
            : DriveInfo.GetDrives()
                .Select(drive => drive.RootDirectory.FullName)
                .Where(mount => Path.GetFullPath(path).StartsWith(
                    mount.TrimEnd('/') + '/', StringComparison.Ordinal))
                .MaxBy(mount => mount.Length) ?? root;
    }

    private static async Task<bool> IsUnfinishedCopyAsync(
        string home,
        string copy,
        CancellationToken cancellationToken)
    {
        await using var source = OpenSharedRead(home);
        await using var partial = OpenSharedRead(copy);
        return await InterruptedCopy.HoldsNothingNewAsync(source, partial, cancellationToken);
    }

    private static async Task<bool> MatchesAsync(
        string path,
        long length,
        string? sha256,
        CancellationToken cancellationToken) =>
        new FileInfo(path).Length == length
        && (string.IsNullOrWhiteSpace(sha256)
            || string.Equals(await HashAsync(path, cancellationToken), sha256, StringComparison.OrdinalIgnoreCase));

    private static async Task<string> HashAsync(string path, CancellationToken cancellationToken)
    {
        await using var stream = OpenSharedRead(path);
        return Convert.ToHexString(await SHA256.HashDataAsync(stream, cancellationToken));
    }

    private static FileStream OpenSharedRead(string path) =>
        new(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, bufferSize: 1024 * 1024);

    private static void AddExisting(List<string> list, IEnumerable<string> paths) =>
        list.AddRange(paths.Where(path => File.Exists(path) && !list.Contains(path, PathComparer)).ToList());
}
