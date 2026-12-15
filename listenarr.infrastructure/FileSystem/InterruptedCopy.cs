namespace Listenarr.Infrastructure.FileSystem;

internal static class InterruptedCopy
{
    // The smallest unit a disk keeps or loses when power fails in the middle of a write.
    private const int BlockSize = 4096;

    /// <summary>
    /// Whether <paramref name="copy"/> holds nothing that <paramref name="source"/> does not: it is no
    /// longer, and each of its blocks is either the source's or was never filled in.
    /// </summary>
    public static async Task<bool> HoldsNothingNewAsync(
        Stream source,
        Stream copy,
        CancellationToken cancellationToken)
    {
        if (copy.Length > source.Length)
        {
            return false;
        }

        var copyBlock = new byte[BlockSize];
        var sourceBlock = new byte[BlockSize];
        while (true)
        {
            var read = await copy.ReadAtLeastAsync(
                copyBlock, BlockSize, throwOnEndOfStream: false, cancellationToken);
            if (read == 0)
            {
                return true;
            }

            var expected = await source.ReadAtLeastAsync(
                sourceBlock.AsMemory(0, read), read, throwOnEndOfStream: false, cancellationToken);
            if (expected != read
                || !copyBlock.AsSpan(0, read).SequenceEqual(sourceBlock.AsSpan(0, read))
                    && copyBlock.AsSpan(0, read).ContainsAnyExcept((byte)0))
            {
                return false;
            }
        }
    }
}
