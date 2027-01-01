// Hides a made-up text the way the C# version hides a key, for the Rust version to read.
using Microsoft.AspNetCore.DataProtection;

var folder = Directory.CreateDirectory(args[0]).FullName;
var provider = DataProtectionProvider.Create(
    new DirectoryInfo(Path.Combine(folder, "keys")), options => options.SetApplicationName("Listenarr"));
var protector = provider.CreateProtector("Listenarr.ConfigurationService.ProwlarrImport");
File.WriteAllText(Path.Combine(folder, "hidden.txt"), protector.Protect("a made-up key"));
