using Listenarr.Tests.Common;
using Microsoft.Win32.SafeHandles;

namespace Listenarr.Tests.Features.Infrastructure.FileSystem;

[Trait("Name", "WindowsFileIdTests")]
[Trait("Category", "Infrastructure")]
public sealed class WindowsFileIdTests : BaseTests
{
    [Fact]
    public void TryReadLegacy_ReadsAnOpenFileOnlyOnWindows()
    {
        var path = Path.Join(FileService.GetTempDirectory("windows-file-id"), "book.m4b");
        File.WriteAllText(path, "audio");
        using SafeFileHandle handle = File.OpenHandle(path);

        var read = WindowsFileId.TryReadLegacy(handle, out var id);

        Assert.Equal(OperatingSystem.IsWindows(), read);
        Assert.Equal(OperatingSystem.IsWindows(), id.Low != 0);
    }
}
