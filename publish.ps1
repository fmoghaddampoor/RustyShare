param(
    [switch]$SkipBuild,
    [int]$KeepCount = 5,
    [string]$PublishRoot = (Join-Path $PSScriptRoot "publish")
)

$ErrorActionPreference = "Stop"

if ($KeepCount -lt 1) {
    throw "KeepCount must be at least 1."
}

$repoRoot = $PSScriptRoot
$cargoTomlPath = Join-Path $repoRoot "Cargo.toml"
if (-not (Test-Path $cargoTomlPath)) {
    throw "Cargo.toml not found at $cargoTomlPath"
}

$cargoContent = Get-Content -Path $cargoTomlPath -Raw
$versionMatch = [regex]::Match($cargoContent, '(?m)^version\s*=\s*"([^"]+)"')
$version = if ($versionMatch.Success) { $versionMatch.Groups[1].Value } else { "0.1.0" }

$releaseDir = Join-Path $repoRoot "target\release"

if (-not $SkipBuild) {
    # Clean up stale .old binaries from prior builds; rename locked running exes so Cargo can link cleanly
    if (Test-Path $releaseDir) {
        Get-ChildItem -Path $releaseDir -Filter "*.old" -File -ErrorAction SilentlyContinue | ForEach-Object {
            Remove-Item -Path $_.FullName -Force -ErrorAction SilentlyContinue
        }
        $lockStamp = (Get-Date).ToString("yyyyMMdd_HHmmss_fff")
        foreach ($exeName in @("rustyshare.exe", "rustyshare-mcp.exe")) {
            $exePath = Join-Path $releaseDir $exeName
            if (Test-Path $exePath) {
                try {
                    $fs = [System.IO.File]::Open($exePath, 'Open', 'ReadWrite', 'None')
                    $fs.Dispose()
                }
                catch {
                    $backupName = "$exeName.$lockStamp.old"
                    Write-Host "Binary $exeName is currently running; renaming to $backupName before rebuild..." -ForegroundColor Yellow
                    Rename-Item -Path $exePath -NewName $backupName -Force
                }
            }
        }
    }

    Write-Host "Building RustyShare release binaries..." -ForegroundColor Cyan
    Push-Location $repoRoot
    try {
        & cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
    }
}

$guiExe = Join-Path $releaseDir "rustyshare.exe"
$mcpExe = Join-Path $releaseDir "rustyshare-mcp.exe"

if (-not (Test-Path $guiExe)) {
    throw "Missing release binary: $guiExe"
}
if (-not (Test-Path $mcpExe)) {
    throw "Missing release binary: $mcpExe"
}

if (-not (Test-Path $PublishRoot)) {
    New-Item -ItemType Directory -Path $PublishRoot -Force | Out-Null
}

$folderName = "RustyShare_v$version"
$publishDir = Join-Path $PublishRoot $folderName
New-Item -ItemType Directory -Path $publishDir -Force | Out-Null

# Safely rename any locked running exes in the version folder before overwriting
Get-ChildItem -Path $publishDir -Filter "*.old" -File -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-Item -Path $_.FullName -Force -ErrorAction SilentlyContinue
}
$pubLockStamp = (Get-Date).ToString("yyyyMMdd_HHmmss_fff")
foreach ($exeName in @("rustyshare.exe", "rustyshare-mcp.exe")) {
    $existingExe = Join-Path $publishDir $exeName
    if (Test-Path $existingExe) {
        try {
            $fs = [System.IO.File]::Open($existingExe, 'Open', 'ReadWrite', 'None')
            $fs.Dispose()
        }
        catch {
            $backupName = "$exeName.$pubLockStamp.old"
            Write-Host "Published $exeName is currently running; renaming to $backupName..." -ForegroundColor Yellow
            Rename-Item -Path $existingExe -NewName $backupName -Force
        }
    }
}

$destGui = Join-Path $publishDir "rustyshare.exe"
$destMcp = Join-Path $publishDir "rustyshare-mcp.exe"
Copy-Item -Path $guiExe -Destination $destGui -Force
Copy-Item -Path $mcpExe -Destination $destMcp -Force

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

$mcpConfigObj = @{
    mcpServers = @{
        rustyshare = @{
            command = $destMcp
            args = @()
        }
    }
}
$mcpConfigJson = ($mcpConfigObj | ConvertTo-Json -Depth 4).TrimEnd("`r", "`n")
[System.IO.File]::WriteAllText((Join-Path $publishDir "mcp_config.example.json"), $mcpConfigJson, $utf8NoBom)

$guiHash = (Get-FileHash -Path $destGui -Algorithm SHA256).Hash
$mcpHash = (Get-FileHash -Path $destMcp -Algorithm SHA256).Hash
$guiSize = (Get-Item $destGui).Length
$mcpSize = (Get-Item $destMcp).Length

$buildInfoLines = @(
    "Product: RustyShare"
    "Version: $version"
    "PublishedAt: $((Get-Date).ToString('o'))"
    "rustyshare.exe: $guiSize bytes (SHA256: $guiHash)"
    "rustyshare-mcp.exe: $mcpSize bytes (SHA256: $mcpHash)"
)
$buildInfoText = ($buildInfoLines -join "`r`n").TrimEnd("`r", "`n")
[System.IO.File]::WriteAllText((Join-Path $publishDir "BUILD_INFO.txt"), $buildInfoText, $utf8NoBom)
(Get-Item $publishDir).LastWriteTime = Get-Date

# Retention: keep only the newest $KeepCount publish folders
$allPublishes = Get-ChildItem -Path $PublishRoot -Directory -Filter "RustyShare_v*" |
    Sort-Object -Property LastWriteTime -Descending

$kept = @($allPublishes | Select-Object -First $KeepCount)
$pruned = @($allPublishes | Select-Object -Skip $KeepCount)

foreach ($old in $pruned) {
    try {
        Remove-Item -Path $old.FullName -Recurse -Force
        Write-Host "Pruned old publish: $($old.Name)" -ForegroundColor Yellow
    }
    catch {
        Write-Host "Skipped locked old publish: $($old.Name)" -ForegroundColor Yellow
    }
}

Write-Host "Published to: $publishDir" -ForegroundColor Green
Write-Host "Retained publishes ($($kept.Count)/$KeepCount):" -ForegroundColor Cyan
foreach ($item in $kept) {
    Write-Host "  - $($item.FullName)"
}