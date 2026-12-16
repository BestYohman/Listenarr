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
        bool homeMayDiffer,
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
                await SortCopiesAsync(home, copies, length, sha256, homeMayDiffer, outcome, cancellationToken);
                return;
            }

            Exception? unreadable = null;
            foreach (var copy in copies)
            {
                bool matches;
                try
                {
                    matches = await MatchesAsync(copy, length, sha256, cancellationToken);
                }
                catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
                {
                    unreadable = exception;
                    continue;
                }

                if (matches)
                {
                    await BringBackAsync(copy, home, cancellationToken);
                    outcome.Restored++;
                    copies.RemoveAll(path => !File.Exists(path));
                    await SortCopiesAsync(home, copies, length, sha256, homeMayDiffer, outcome, cancellationToken);
                    return;
                }
            }

            if (unreadable != null)
            {
                // It may be the book, held by another program for a moment.
                throw new IOException("A copy that may be the book could not be read.", unreadable);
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

    /// <summary>
    /// The listed file is in its place, so nothing found here keeps the book locked: what cannot be read or
    /// compared is named for the user to look at.
    /// </summary>
    private async Task SortCopiesAsync(
        string home,
        IReadOnlyCollection<string> copies,
        long length,
        string? sha256,
        bool homeMayDiffer,
        UnlockOutcome outcome,
        CancellationToken cancellationToken)
    {
        var expected = sha256;
        var homeIsSound = false;
        try
        {
            // Without a copy to compare, reading the whole file again would only take time.
            homeIsSound = new FileInfo(home).Length == length;
            if (homeIsSound && copies.Count > 0)
            {
                // Without a recorded hash the listed file itself is the measure.
                var actual = await HashAsync(home, cancellationToken);
                expected = string.IsNullOrWhiteSpace(sha256) ? actual : sha256;
                homeIsSound = string.Equals(actual, expected, StringComparison.OrdinalIgnoreCase);
            }
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            homeIsSound = homeMayDiffer = false;
            LogUnreadable(exception, home);
        }

        if (!homeIsSound && !homeMayDiffer && !outcome.Doubtful.Contains(home, PathComparer))
        {
            outcome.Doubtful.Add(home);
        }

        foreach (var copy in copies)
        {
            try
            {
                if (homeIsSound && await MatchesAsync(copy, length, expected, cancellationToken))
                {
                    AddExisting(outcome.Left, [copy]);
                    continue;
                }

                if (homeIsSound && await IsUnfinishedCopyAsync(home, copy, cancellationToken))
                {
                    // Everything in it is also in the listed file. Left there, it would stop the next move.
                    File.Delete(copy);
                    continue;
                }
            }
            catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
            {
                LogUnreadable(exception, copy);
            }

            AddExisting(outcome.Check, [copy]);
        }
    }

    private void LogUnreadable(Exception exception, string path) =>
        logger.LogWarning(
            exception,
            "Could not compare {File} while unlocking its audiobook",
            LogRedaction.SanitizeFilePath(path));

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
