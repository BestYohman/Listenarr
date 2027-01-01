<#
Runs a real update on Windows: an older build finds the new one, installs it and starts it. Then a build that
cannot start is offered, and the one before it has to come back. The "GitHub" it asks is a folder on this PC.
#>
param(
    [Parameter(Mandatory)] [string] $Old,
    [Parameter(Mandatory)] [string] $New,
    [Parameter(Mandatory)] [int] $NewBuild,
    [Parameter(Mandatory)] [string] $WorkFolder
)
$ErrorActionPreference = 'Stop'
$name = 'listenarr-rust-win-x64.exe'
$install = Join-Path $WorkFolder 'App with spaces'
$feed = Join-Path $WorkFolder 'feed'
$program = Join-Path $install 'listenarr.exe'
$api = 'http://127.0.0.1:4545/api/v1'

function Publish-Build([int] $Build, [string] $File) {
    $folder = New-Item -ItemType Directory -Force (Join-Path $feed "rust-$Build")
    Copy-Item $File (Join-Path $folder $name)
    $hash = (Get-FileHash (Join-Path $folder $name) -Algorithm SHA256).Hash.ToLower()
    Set-Content (Join-Path $folder "$name.sha256") "$hash  $name"
    $release = @{ tag_name = "rust-$Build"; draft = $false; assets = @(@{ name = $name }, @{ name = "$name.sha256" }) }
    ConvertTo-Json -Depth 5 -InputObject @($release) | Set-Content (Join-Path $feed 'releases.json')
}

function Wait-For([string] $What, [scriptblock] $Condition, [int] $Seconds = 120) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $status = try { Invoke-RestMethod "$api/system/updates" -TimeoutSec 5 } catch { $null }
        if ($status -and (& $Condition $status)) { return $status }
        Start-Sleep 1
    }
    throw "Timed out: $What. Last answer: $($status | ConvertTo-Json -Compress)"
}

function Get-App { @(Get-Process listenarr -ErrorAction SilentlyContinue | Where-Object Path -eq $program) }

$server = $null
try {
    New-Item -ItemType Directory -Force (Join-Path $install 'config/database'), $feed | Out-Null
    Copy-Item $Old $program
    Copy-Item reference/recorded/config.json (Join-Path $install 'config')
    Copy-Item reference/recorded/test.db (Join-Path $install 'config/database/listenarr.db')
    Publish-Build $NewBuild $New
    $server = Start-Process python -ArgumentList '-m', 'http.server', '8099', '--bind', '127.0.0.1' -WorkingDirectory $feed -PassThru -WindowStyle Hidden
    $env:LISTENARR_UPDATE_TEST_FEED = 'http://127.0.0.1:8099'
    # Python can take a while to start.
    $isUp = $false
    for ($i = 0; $i -lt 60 -and -not $isUp; $i++) {
        try { Invoke-WebRequest 'http://127.0.0.1:8099/releases.json' -TimeoutSec 5 | Out-Null; $isUp = $true } catch { Start-Sleep 1 }
    }
    if (-not $isUp) { throw 'The pretend GitHub did not start' }

    # With a window, as after a double click. The helper then has to open a new one.
    Start-Process $program -WorkingDirectory $install
    $status = Wait-For 'the old build starts' { param($s) $s.currentBuild -eq 1 }
    if (-not $status.canInstall) { throw 'The old build says it cannot be updated' }
    $books = (Invoke-RestMethod "$api/library" | ConvertTo-Json -Depth 10 -Compress)

    $status = Invoke-RestMethod "$api/system/updates/check" -Method Post
    if ($status.latestBuild -ne $NewBuild) { throw "The new build was not found: $($status.message)" }
    Invoke-RestMethod "$api/system/updates/install" -Method Post | Out-Null
    $status = Wait-For 'the new build runs' { param($s) $s.currentBuild -eq $NewBuild }
    "::notice::Updated: $($status.message)"
    Wait-For 'only one copy runs' { (Get-App).Count -eq 1 } 30 | Out-Null
    if ((Invoke-RestMethod "$api/library" | ConvertTo-Json -Depth 10 -Compress) -ne $books) { throw 'The library changed' }

    # A program that ends at once stands in for a build that cannot start.
    Publish-Build ($NewBuild + 1) "$env:SystemRoot\System32\where.exe"
    Invoke-RestMethod "$api/system/updates/check" -Method Post | Out-Null
    $before = (Get-App)[0].Id
    Invoke-RestMethod "$api/system/updates/install" -Method Post | Out-Null
    $status = Wait-For 'the build before it is put back' {
        param($s) $s.currentBuild -eq $NewBuild -and $s.isProblem -and (Get-App).Count -eq 1 -and (Get-App)[0].Id -ne $before
    }
    "::notice::Put back: $($status.message)"
    Get-Content (Join-Path $install 'update/update.log') | ForEach-Object { "::notice::update.log: $_" }
    if ((Invoke-RestMethod "$api/library" | ConvertTo-Json -Depth 10 -Compress) -ne $books) { throw 'The library changed' }
}
catch {
    "::error::$_"
    Get-Content (Join-Path $install 'update/update.log') -Tail 12 -ErrorAction SilentlyContinue | ForEach-Object { "::error::update.log: $_" }
    Get-ChildItem (Join-Path $install 'config/logs') -ErrorAction SilentlyContinue | Get-Content -Tail 12 | ForEach-Object { "::error::log: $_" }
    throw
}
finally {
    Get-Process listenarr, previous -ErrorAction SilentlyContinue | Stop-Process -Force
    if ($server) { Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue }
}
