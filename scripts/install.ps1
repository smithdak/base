param(
    [string]$Version = "",
    [string]$InstallDir = ""
)

$ErrorActionPreference = "Stop"
$Repo = "smithdak/base"

if ([string]::IsNullOrWhiteSpace($Version) -and -not [string]::IsNullOrWhiteSpace($env:BASE_VERSION)) {
    $Version = $env:BASE_VERSION.Trim()
}

if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    if (-not [string]::IsNullOrWhiteSpace($env:BASE_INSTALL_DIR)) {
        $InstallDir = $env:BASE_INSTALL_DIR.Trim()
    } else {
        $InstallDir = "$env:USERPROFILE\.local\bin"
    }
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{
        "Accept" = "application/vnd.github+json"
        "User-Agent" = "base-installer"
    }
    $Version = $release.tag_name
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    throw "Could not determine latest release tag from GitHub."
}

$Version = $Version.Trim()
if ($Version -notmatch '^v?[0-9A-Za-z._+-]+$' -or $Version.Contains("..")) {
    throw "Invalid BASE_VERSION / -Version '$Version': expected a release tag such as v2.0.0."
}

if (-not $Version.StartsWith("v")) {
    $Version = "v$Version"
}

$Asset = "base-$Version-x86_64-pc-windows-msvc.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Version"
$TempDir = Join-Path $env:TEMP ("base-install-" + [guid]::NewGuid().ToString("N"))

try {
    New-Item -ItemType Directory -Force -Path $TempDir | Out-Null
    $ArchivePath = Join-Path $TempDir $Asset
    $SumsPath = Join-Path $TempDir "SHA256SUMS.txt"

    Write-Host "Downloading $Asset and SHA256SUMS.txt..."
    Invoke-WebRequest -Uri "$BaseUrl/$Asset" -OutFile $ArchivePath
    Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsPath

    $Expected = $null
    foreach ($line in (Get-Content -Path $SumsPath)) {
        if ($line -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
            if ($Matches[2].Trim() -eq $Asset) {
                $Expected = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }
    if (-not $Expected) {
        throw "Checksum entry not found for $Asset in SHA256SUMS.txt."
    }

    $Actual = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Actual -ne $Expected) {
        throw "SHA-256 verification failed for $Asset (expected $Expected, got $Actual)."
    }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $ExtractDir = Join-Path $TempDir "dist"
    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force
    $TargetExe = Join-Path $InstallDir "base.exe"
    Move-Item -Path (Join-Path $ExtractDir "base.exe") -Destination $TargetExe -Force

    $InstalledVersion = & $TargetExe --version
    Write-Host "Verified SHA-256 ($Actual) and installed $InstalledVersion to $TargetExe"

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (($UserPath -split ";") -notcontains $InstallDir -and ($env:Path -split ";") -notcontains $InstallDir) {
        Write-Host "Add $InstallDir to your PATH if it is not already present."
    }
}
finally {
    if (Test-Path $TempDir) {
        Remove-Item -Recurse -Force $TempDir
    }
}
