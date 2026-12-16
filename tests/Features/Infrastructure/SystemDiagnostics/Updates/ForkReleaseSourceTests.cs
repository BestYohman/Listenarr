using System.Net;
using System.Security.Cryptography;
using Listenarr.Infrastructure.SystemDiagnostics.Updates;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Infrastructure.SystemDiagnostics.Updates;

[Trait("Name", nameof(ForkReleaseSourceTests))]
[Trait("Category", "SystemDiagnostics")]
public sealed class ForkReleaseSourceTests : BaseTests
{
    private const string Package = ForkReleaseSource.PackageName;
    private static readonly byte[] Content = "the new build"u8.ToArray();
    private static readonly string Hash = Convert.ToHexStringLower(SHA256.HashData(Content));

    [Fact]
    public async Task FindNewestAsync_TakesTheHighestBuildThatIsPublishedInFull()
    {
        var requests = new List<string>();
        var source = CreateSource(requests, _ => Json($$"""
            [
              {"tag_name":"upgrades-9","draft":false,"assets":[{{Assets(5)}}]},
              {"tag_name":"upgrades-24","draft":false,"assets":[{{Assets(7)}}]},
              {"tag_name":"upgrades-30","draft":true,"assets":[{{Assets(7)}}]},
              {"tag_name":"upgrades-31","draft":false,"assets":[{"name":"{{Package}}","size":7}]},
              {"tag_name":"v9.9.9","draft":false,"assets":[{{Assets(7)}}]}
            ]
            """));

        Assert.Equal(new ForkRelease(24, 7, Hash), await source.FindNewestAsync(CancellationToken.None));
        Assert.StartsWith(
            "https://api.github.com/repos/BestYohman/Listenarr/releases",
            Assert.Single(requests),
            StringComparison.Ordinal);
    }

    [Fact]
    public async Task DownloadAsync_KeepsABuildThatMatchesItsChecksum()
    {
        var file = Path.Join(FileService.GetTempDirectory("update-download"), "download.zip");
        var requests = new List<string>();
        var source = CreateSource(requests, url => Bytes(url.EndsWith(".sha256", StringComparison.Ordinal)
            ? System.Text.Encoding.UTF8.GetBytes($"{Hash}  {Package}\n")
            : Content));

        await source.DownloadAsync(new ForkRelease(24, Content.Length, Hash), file, CancellationToken.None);

        Assert.Equal(Content, await File.ReadAllBytesAsync(file));
        Assert.All(requests, url => Assert.StartsWith(
            "https://github.com/BestYohman/Listenarr/releases/download/upgrades-24/", url, StringComparison.Ordinal));
    }

    [Theory]
    [InlineData("another build", 100)]
    [InlineData("the new build, and more", 13)]
    public async Task DownloadAsync_ContentThatDoesNotMatch_IsRefused(string served, int size)
    {
        var file = Path.Join(FileService.GetTempDirectory("update-download"), "download.zip");
        var source = CreateSource([], url => Bytes(System.Text.Encoding.UTF8.GetBytes(
            url.EndsWith(".sha256", StringComparison.Ordinal) ? $"{Hash}  {Package}\n" : served)));

        await Assert.ThrowsAsync<InvalidDataException>(() =>
            source.DownloadAsync(new ForkRelease(24, size, null), file, CancellationToken.None));
    }

    private static string Assets(int size) =>
        $$"""{"name":"{{Package}}","size":{{size}},"digest":"sha256:{{Hash}}"},{"name":"{{Package}}.sha256","size":97}""";

    private static HttpResponseMessage Json(string content) =>
        new(HttpStatusCode.OK) { Content = new StringContent(content, System.Text.Encoding.UTF8, "application/json") };

    private static HttpResponseMessage Bytes(byte[] content) =>
        new(HttpStatusCode.OK) { Content = new ByteArrayContent(content) };

    private static ForkReleaseSource CreateSource(List<string> requests, Func<string, HttpResponseMessage> respond)
    {
        var clients = new Mock<IHttpClientFactory>();
        clients.Setup(factory => factory.CreateClient(ForkReleaseSource.HttpClientName))
            .Returns(() => new HttpClient(new Handler(requests, respond)));
        return new ForkReleaseSource(clients.Object);
    }

    private sealed class Handler(List<string> requests, Func<string, HttpResponseMessage> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            var url = request.RequestUri!.ToString();
            requests.Add(url);
            return Task.FromResult(respond(url));
        }
    }
}
