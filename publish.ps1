param(
    [ValidateSet("patch", "minor", "major", "none")]
    [string]$Bump = "patch",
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

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$cargoContent = [System.IO.File]::ReadAllText($cargoTomlPath, $utf8NoBom)
$versionMatch = [regex]::Match($cargoContent, '(?m)^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"')
if (-not $versionMatch.Success) {
    throw "Cargo.toml must declare a X.Y.Z semver version"
}

[int]$major = $versionMatch.Groups[1].Value
[int]$minor = $versionMatch.Groups[2].Value
[int]$patch = $versionMatch.Groups[3].Value
$oldVersion = "$major.$minor.$patch"

if (-not (Test-Path $PublishRoot)) {
    New-Item -ItemType Directory -Path $PublishRoot -Force | Out-Null
}

if ($Bump -ne "none") {
    switch ($Bump) {
        "patch" { $patch++ }
        "minor" { $minor++; $patch = 0 }
        "major" { $major++; $minor = 0; $patch = 0 }
    }
    while (Test-Path (Join-Path $PublishRoot "RustyShare_v$major.$minor.$patch")) {
        $patch++
    }
    $version = "$major.$minor.$patch"
    $pkgRegex = New-Object System.Text.RegularExpressions.Regex('(?m)^version\s*=\s*"\d+\.\d+\.\d+"')
    $updatedCargo = $pkgRegex.Replace($cargoContent, "version = `"$version`"", 1).TrimEnd("`r", "`n")
    [System.IO.File]::WriteAllText($cargoTomlPath, $updatedCargo, $utf8NoBom)
    Write-Host "Bumped RustyShare version: $oldVersion -> $version" -ForegroundColor Cyan
} else {
    $version = $oldVersion
}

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

    Write-Host "Building RustyShare v$version release binaries..." -ForegroundColor Cyan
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
try { (Get-Item $publishDir).LastWriteTime = Get-Date } catch {}

# Clean up any legacy date-stamped folders (e.g. RustyShare_v0.1.0_2026-11-27_...)
Get-ChildItem -Path $PublishRoot -Directory -Filter "RustyShare_v*_*" | ForEach-Object {
    try {
        Remove-Item -Path $_.FullName -Recurse -Force
        Write-Host "Removed legacy date-stamped folder: $($_.Name)" -ForegroundColor Yellow
    }
    catch {
        Write-Host "Skipped locked legacy folder: $($_.Name)" -ForegroundColor Yellow
    }
}

# Retention: keep only the newest $KeepCount clean semver publish folders
$allPublishes = Get-ChildItem -Path $PublishRoot -Directory -Filter "RustyShare_v*" |
    Where-Object { $_.Name -match '^RustyShare_v(\d+)\.(\d+)\.(\d+)$' } |
    Sort-Object -Property { [version]($_.Name -replace '^RustyShare_v', '') } -Descending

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