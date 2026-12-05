param(
    [ValidateSet("patch", "minor", "major", "none")]
    [string]$Bump = "patch",
    [switch]$SkipBuild,
    [int]$KeepCount = 5,
    [string]$PublishRoot = (Join-Path $PSScriptRoot "publish"),
    [string]$InnoSetupCompiler = $env:RUSTYSHARE_ISCC
)

$ErrorActionPreference = "Stop"

if ($KeepCount -lt 1) {
    throw "KeepCount must be at least 1."
}
if ($SkipBuild -and $Bump -ne 'none') {
    throw '-SkipBuild requires -Bump none so the installer matches the built version.'
}

if (-not $InnoSetupCompiler) {
    $iscc = Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($iscc) {
        $InnoSetupCompiler = $iscc.Source
    } else {
        $InnoSetupCompiler = @(${env:ProgramFiles(x86)}, $env:ProgramFiles, "$env:LOCALAPPDATA\Programs") |
            Where-Object { $_ } |
            ForEach-Object { Join-Path $_ 'Inno Setup 6\ISCC.exe' } |
            Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
            Select-Object -First 1
    }
}
if (-not $InnoSetupCompiler -or -not (Test-Path -LiteralPath $InnoSetupCompiler -PathType Leaf)) {
    throw 'Install Inno Setup 6 or pass -InnoSetupCompiler with the path to ISCC.exe.'
}

$repoRoot = $PSScriptRoot
$gitBranch = & git -C $repoRoot symbolic-ref --quiet --short HEAD
if ($LASTEXITCODE -ne 0) {
    throw 'Publish from a checked-out Git branch so the release can be committed and pushed.'
}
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
$PublishRoot = (Resolve-Path -LiteralPath $PublishRoot).ProviderPath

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
$installerScript = Join-Path $repoRoot 'installer\RustyShare.iss'
Write-Host "Building RustyShare installer v$version..." -ForegroundColor Cyan
& $InnoSetupCompiler '/Qp' "/DAppVersion=$version" "/DReleaseDir=$publishDir" "/O$publishDir" $installerScript
if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup compilation failed with exit code $LASTEXITCODE"
}
$versionedInstaller = Join-Path $publishDir "RustyShare-Setup-$version.exe"
$installerHash = (Get-FileHash -LiteralPath $versionedInstaller -Algorithm SHA256).Hash
$installerSize = (Get-Item -LiteralPath $versionedInstaller).Length
$buildInfoLines += "RustyShare-Setup-$version.exe: $installerSize bytes (SHA256: $installerHash)"
$buildInfoText = $buildInfoLines -join "`r`n"
[System.IO.File]::WriteAllText((Join-Path $publishDir "BUILD_INFO.txt"), $buildInfoText, $utf8NoBom)
$installerDir = Join-Path $PublishRoot 'installer'
New-Item -ItemType Directory -Path $installerDir -Force | Out-Null
$latestInstaller = Join-Path $installerDir 'RustyShare-Setup.exe'
$stagedInstaller = Join-Path $installerDir "RustyShare-Setup-$([guid]::NewGuid()).tmp"
$backupInstaller = "$stagedInstaller.bak"
try {
    Copy-Item -LiteralPath $versionedInstaller -Destination $stagedInstaller
    if ([System.IO.File]::Exists($latestInstaller)) {
        [System.IO.File]::Replace($stagedInstaller, $latestInstaller, $backupInstaller)
    } else {
        [System.IO.File]::Move($stagedInstaller, $latestInstaller)
    }
} finally {
    foreach ($temporaryInstaller in @($stagedInstaller, $backupInstaller)) {
        if (Test-Path -LiteralPath $temporaryInstaller) {
            Remove-Item -LiteralPath $temporaryInstaller -Force
        }
    }
}
try { (Get-Item $publishDir).LastWriteTime = Get-Date } catch {}

function Remove-PublishDirectory($Item) {
    $resolved = (Resolve-Path -LiteralPath $Item.FullName).ProviderPath
    if ((Split-Path -Parent $resolved) -ne $PublishRoot -or
        ($Item.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected publish directory: $resolved"
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}

# Clean up any legacy date-stamped folders (e.g. RustyShare_v0.1.0_2026-11-27_...)
Get-ChildItem -Path $PublishRoot -Directory -Filter "RustyShare_v*_*" | ForEach-Object {
    try {
        Remove-PublishDirectory $_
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
        Remove-PublishDirectory $old
        Write-Host "Pruned old publish: $($old.Name)" -ForegroundColor Yellow
    }
    catch {
        Write-Host "Skipped locked old publish: $($old.Name)" -ForegroundColor Yellow
    }
}

Write-Host "Published to: $publishDir" -ForegroundColor Green
Write-Host "Latest installer: $latestInstaller" -ForegroundColor Green
Write-Host "Retained publishes ($($kept.Count)/$KeepCount):" -ForegroundColor Cyan
foreach ($item in $kept) {
    Write-Host "  - $($item.FullName)"
}

Write-Host "Installing RustyShare v$version for the current user..." -ForegroundColor Cyan
$setupLog = Join-Path ([System.IO.Path]::GetTempPath()) "RustyShare-Setup-$([guid]::NewGuid()).log"
$setupProcess = Start-Process -FilePath $latestInstaller `
    -ArgumentList '/SP-', '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/RESTARTEXITCODE=3010', "/LOG=`"$setupLog`"" `
    -WindowStyle Hidden -PassThru
# Wait for setup's exit code while allowing the installed GUI to keep running.
$setupProcess.WaitForExit()
if ($setupProcess.ExitCode -in 8, 3010) {
    throw "RustyShare v$version was published. Windows must restart to finish the installation. Setup log: $setupLog"
}
if ($setupProcess.ExitCode -ne 0) {
    throw "RustyShare v$version was published. Setup exited with code $($setupProcess.ExitCode). Setup log: $setupLog"
}
Remove-Item -LiteralPath $setupLog -ErrorAction SilentlyContinue
Write-Host "Installed RustyShare v$version." -ForegroundColor Green

# Exclude packaged files even when PublishRoot points somewhere inside the repository.
$gitExclusions = @()
$repoPrefix = $repoRoot.TrimEnd('\', '/') + '\'
$publishArtifacts = @(Get-ChildItem -LiteralPath $PublishRoot -Directory -Filter 'RustyShare_v*' |
    ForEach-Object { $_.FullName }) + @($latestInstaller)
foreach ($artifact in $publishArtifacts) {
    if ($artifact.StartsWith($repoPrefix, [StringComparison]::OrdinalIgnoreCase)) {
        $relativePath = $artifact.Substring($repoPrefix.Length).Replace('\', '/')
        & git -C $repoRoot check-ignore --quiet -- $relativePath
        if ($LASTEXITCODE -eq 1) {
            $gitExclusions += ":(top,exclude,literal)$relativePath"
        } elseif ($LASTEXITCODE -ne 0) {
            throw "Could not check whether Git ignores $relativePath."
        }
    }
}

if ($gitExclusions.Count -eq 0) {
    & git -C $repoRoot add --all
} else {
    & git -C $repoRoot add --all -- . @gitExclusions
}
if ($LASTEXITCODE -ne 0) {
    throw 'RustyShare was installed, but staging the publish changes failed.'
}
& git -C $repoRoot diff --cached --quiet
$stagedStatus = $LASTEXITCODE
if ($stagedStatus -eq 1) {
    & git -C $repoRoot commit -m "Publish RustyShare v$version"
    if ($LASTEXITCODE -ne 0) {
        throw 'RustyShare was installed, but committing the publish changes failed.'
    }
} elseif ($stagedStatus -ne 0) {
    throw 'RustyShare was installed, but checking the staged changes failed.'
}

$gitRemote = & git -C $repoRoot config --get "branch.$gitBranch.remote"
$gitTarget = & git -C $repoRoot config --get "branch.$gitBranch.merge"
if ($gitRemote -and $gitTarget) {
    & git -C $repoRoot push $gitRemote "HEAD:$gitTarget"
} else {
    & git -C $repoRoot push --set-upstream origin $gitBranch
}
if ($LASTEXITCODE -ne 0) {
    throw 'RustyShare was installed, but pushing the publish commit failed.'
}
