<#
Runs a real update on Windows: an older build finds the new one, installs it and starts it. Then a build that
cannot start is offered, and the one before it has to come back. The "GitHub" it asks is a folder on this PC.
#>
param(
    [Parameter(Mandatory)] [string] $OldPackage,
    [Parameter(Mandatory)] [string] $NewPackage,
    [Parameter(Mandatory)] [int] $NewBuild,
    [Parameter(Mandatory)] [string] $WorkFolder
)
$ErrorActionPreference = 'Stop'
$name = 'listenarr-upgrades-win-x64.zip'
$install = Join-Path $WorkFolder 'App with spaces'
$feed = Join-Path $WorkFolder 'feed'
$program = Join-Path $install 'Listenarr.Api.exe'
$api = 'http://localhost:4545/api/v1'

function Publish-Build([int] $Build, [string] $Package) {
    $folder = New-Item -ItemType Directory -Force (Join-Path $feed "upgrades-$Build")
    Copy-Item $Package (Join-Path $folder $name)
    $hash = (Get-FileHash (Join-Path $folder $name) -Algorithm SHA256).Hash.ToLower()
    Set-Content (Join-Path $folder "$name.sha256") "$hash  $name"
    $release = @{
        tag_name = "upgrades-$Build"; draft = $false
        assets = @(
            @{ name = $name; size = (Get-Item (Join-Path $folder $name)).Length; digest = "sha256:$hash" },
            @{ name = "$name.sha256"; size = 97 })
    }
    ConvertTo-Json -Depth 5 -InputObject @($release) | Set-Content (Join-Path $feed 'releases.json')
}

function Get-Status {
    try { Invoke-RestMethod "$api/system/updates" -Headers $headers -TimeoutSec 5 } catch { $null }
}

function Wait-For([string] $What, [scriptblock] $Condition, [int] $Seconds = 180) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $status = Get-Status
        if ($status -and (& $Condition $status)) { return $status }
        Start-Sleep 2
    }
    throw "Timed out: $What. Last answer: $($status | ConvertTo-Json -Compress)"
}

function Get-App { @(Get-Process Listenarr.Api -ErrorAction SilentlyContinue | Where-Object Path -eq $program) }

$server = $null
try {
    New-Item -ItemType Directory -Force $install, $feed | Out-Null
    Expand-Archive $OldPackage $install
    Set-Content (Join-Path $install 'my-own-file.txt') 'mine'
    Publish-Build $NewBuild $NewPackage
    $server = Start-Process python -ArgumentList '-m', 'http.server', '8099', '--bind', '127.0.0.1' -WorkingDirectory $feed -PassThru -WindowStyle Hidden
    $env:LISTENARR_UPDATE_TEST_FEED = 'http://127.0.0.1:8099'

    $headers = @{}
    # With a window, as after a double click. The helper then has to open a new one.
    Start-Process $program -WorkingDirectory $install
    $status = Wait-For 'the old build starts' { param($s) $s.currentBuild -eq 1 }
    if (-not $status.canInstall) { throw 'The old build says it cannot be updated' }
    $key = (Get-Content (Join-Path $install 'config/config.json') -Raw | ConvertFrom-Json).apiKey
    if ($key) { $headers = @{ 'X-Api-Key' = $key } }
    $profiles = (Invoke-RestMethod "$api/qualityprofile" -Headers $headers | ConvertTo-Json -Depth 10 -Compress)

    $status = Invoke-RestMethod "$api/system/updates/check" -Method Post -Headers $headers
    if ($status.latestBuild -ne $NewBuild) { throw "The new build was not found: $($status.message)" }
    Invoke-RestMethod "$api/system/updates/install" -Method Post -Headers $headers | Out-Null
    $status = Wait-For 'the new build runs' { param($s) $s.currentBuild -eq $NewBuild }
    "::notice::Updated: $($status.message)"
    if ((Get-App).Count -ne 1) { throw "$((Get-App).Count) copies are running" }
    if ((Get-Content (Join-Path $install 'my-own-file.txt')) -ne 'mine') { throw 'A file of the user was changed' }
    $after = (Invoke-RestMethod "$api/qualityprofile" -Headers $headers | ConvertTo-Json -Depth 10 -Compress)
    if ($after -ne $profiles) { throw 'The quality profiles changed' }

    # A program that ends at once stands in for a build that cannot start.
    $broken = Join-Path $WorkFolder 'broken'
    New-Item -ItemType Directory -Force (Join-Path $broken 'wwwroot') | Out-Null
    Copy-Item "$env:SystemRoot\System32\where.exe" (Join-Path $broken 'Listenarr.Api.exe')
    Set-Content (Join-Path $broken 'wwwroot/index.html') 'broken'
    Compress-Archive "$broken/*" (Join-Path $WorkFolder 'broken.zip')
    Publish-Build ($NewBuild + 1) (Join-Path $WorkFolder 'broken.zip')
    Invoke-RestMethod "$api/system/updates/check" -Method Post -Headers $headers | Out-Null
    $before = (Get-App)[0].Id
    Invoke-RestMethod "$api/system/updates/install" -Method Post -Headers $headers | Out-Null
    $status = Wait-For 'the build before it is put back' {
        param($s) $s.currentBuild -eq $NewBuild -and $s.isProblem -and (Get-App).Count -eq 1 -and (Get-App)[0].Id -ne $before
    }
    Get-Content (Join-Path $install 'updates/update.log') | ForEach-Object { "::notice::update.log: $_" }
    "::notice::Put back: $($status.message)"
    if ((Get-Content (Join-Path $install 'wwwroot/index.html') -Raw) -notmatch '<div id="app"') { throw 'The old page is not back' }
    $after = (Invoke-RestMethod "$api/qualityprofile" -Headers $headers | ConvertTo-Json -Depth 10 -Compress)
    if ($after -ne $profiles) { throw 'The quality profiles changed' }
}
catch {
    "::error::$_"
    Get-Content (Join-Path $install 'updates/update.log') -Tail 12 -ErrorAction SilentlyContinue | ForEach-Object { "::error::update.log: $_" }
    Get-ChildItem (Join-Path $install 'config/logs') -Filter *.* -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1 |
        Get-Content -Tail 400 | Select-String 'update|\[ERR|\[FTL|Exception' | Select-Object -Last 12 | ForEach-Object { "::error::log: $_" }
    throw
}
finally {
    Get-Process Listenarr.Api -ErrorAction SilentlyContinue | Stop-Process -Force
    if ($server) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
}
