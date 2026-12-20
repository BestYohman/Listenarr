using System.Net;
using Listenarr.Application.Security.Outbound;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Application.Security.Outbound;

[Trait("Name", "SecurityRequestUtilsTests")]
[Trait("Category", "Application")]
public sealed class SecurityRequestUtilsTests : BaseTests
{
    [Theory]
    [InlineData("192.168.2.52")]
    [InlineData("::ffff:192.168.2.52")]
    [InlineData("::ffff:169.254.169.254")]
    [InlineData("::ffff:127.0.0.1")]
    [InlineData("0.0.0.0")]
    [InlineData("::")]
    [InlineData("100.64.0.1")]
    [InlineData("fd00::1")]
    public void IsPrivateOrLoopback_BlocksInternalAddressesHoweverTheyAreWritten(string address) =>
        Assert.True(SecurityRequestUtils.IsPrivateOrLoopback(IPAddress.Parse(address)));

    [Theory]
    [InlineData("8.8.8.8")]
    [InlineData("::ffff:8.8.8.8")]
    [InlineData("100.128.0.1")]
    [InlineData("2001:4860:4860::8888")]
    public void IsPrivateOrLoopback_AllowsPublicAddresses(string address) =>
        Assert.False(SecurityRequestUtils.IsPrivateOrLoopback(IPAddress.Parse(address)));
}
