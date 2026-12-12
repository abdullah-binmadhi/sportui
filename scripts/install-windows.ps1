param(
    [ValidateSet("stable", "rolling")]
    [string] $Channel = "stable"
)

$ErrorActionPreference = "Stop"
$repository = "abdullah-binmadhi/sportui"
$asset = "sportui-windows-x86_64.exe"
$baseDir = Join-Path $env:LOCALAPPDATA "Programs\SportUI"
$programsDir = Split-Path $baseDir -Parent
$exePath = Join-Path $baseDir $asset
$marker = Join-Path $baseDir ".sportui-installed"
$expectedMarker = "sportui-installer-v1"
foreach ($path in @($programsDir, $baseDir, $exePath, $marker)) {
    if (Test-Path $path) {
        $attributes = (Get-Item -Force -LiteralPath $path).Attributes
        if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing to use a reparse-point install path: $path"
        }
    }
    $markerOwned = $false
    if (Test-Path $marker) {
        $markerItem = Get-Item -Force -LiteralPath $marker
        if ($markerItem.PSIsContainer) {
            throw "Refusing to trust a non-file ownership marker: $marker"
        }
        if ([IO.File]::ReadAllText($marker) -cne $expectedMarker) {
            throw "Refusing to trust an invalid SportUI ownership marker: $marker"
        }
        $markerOwned = $true
    }
}

if (-not [Environment]::Is64BitOperatingSystem -or $env:PROCESSOR_ARCHITECTURE -ne "AMD64") {
    throw "This installer supports Windows x86_64 only."
}
if (-not (Get-Command Invoke-RestMethod -ErrorAction SilentlyContinue) -or
    -not (Get-Command Get-FileHash -ErrorAction SilentlyContinue)) {
    throw "Windows PowerShell with Invoke-RestMethod and Get-FileHash is required."
}

$command = Get-Command sportui.exe -ErrorAction SilentlyContinue
if ($null -eq $command) {
    $command = Get-Command sportui -ErrorAction SilentlyContinue
}
if ($null -ne $command -and $command.Source -and
    [IO.Path]::GetFullPath($command.Source) -ne [IO.Path]::GetFullPath($exePath)) {
    throw "Refusing to overwrite existing sportui at '$($command.Source)' (possibly package-managed)."
}
if ((Test-Path $exePath) -and -not $markerOwned) {
    throw "Refusing to overwrite an executable not marked as installed by SportUI: $exePath"
}
if ((Test-Path $exePath) -and (Get-Item -LiteralPath $exePath).PSIsContainer) {
    throw "Refusing to overwrite a non-file install target: $exePath"
}
if ((Test-Path $baseDir) -and -not $markerOwned) {
    throw "Refusing to install into a directory not marked as SportUI-owned: $baseDir"
}
if ((Get-Process -Name sportui -ErrorAction SilentlyContinue) -or
    (Get-Process -Name "sportui-windows-x86_64" -ErrorAction SilentlyContinue)) {
    throw "Close SportUI before installing or upgrading it."
}

$headers = @{ "User-Agent" = "SportUI-Installer" }
if ($Channel -eq "stable") {
    $release = Invoke-RestMethod -Headers $headers `
        -Uri "https://api.github.com/repos/$repository/releases/latest"
    $tag = [string]$release.tag_name
    if ($tag -notmatch '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') {
        throw "GitHub returned an invalid stable release tag."
    }
}
else {
    $tag = "rolling"
}

$stage = Join-Path (Split-Path $baseDir -Parent) (".sportui-download-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $stage | Out-Null
$preserveStage = $false
try {
    $releaseUrl = "https://github.com/$repository/releases/download/$tag"
    $binaryPath = Join-Path $stage $asset
    $manifestPath = Join-Path $stage "SHA256SUMS.txt"
    Invoke-WebRequest -Headers $headers -UseBasicParsing `
        -Uri "$releaseUrl/$asset" -OutFile $binaryPath
    Invoke-WebRequest -Headers $headers -UseBasicParsing `
        -Uri "$releaseUrl/SHA256SUMS.txt" -OutFile $manifestPath

    $escapedAsset = [Regex]::Escape($asset)
    $checksumPattern = "^([A-Fa-f0-9]{64})  " + $escapedAsset + '$'
    $match = Select-String -Path $manifestPath `
        -Pattern $checksumPattern |
        Select-Object -First 1
    if ($null -eq $match) {
        throw "Release checksum manifest has no valid entry for $asset."
    }
    $expectedHash = $match.Matches[0].Groups[1].Value.ToUpperInvariant()
    $actualHash = (Get-FileHash -Algorithm SHA256 -Path $binaryPath).Hash.ToUpperInvariant()
    if ($actualHash -ne $expectedHash) {
        throw "SHA-256 verification failed; nothing was installed."
    }

    $markerStage = Join-Path $stage ".sportui-installed"
    Set-Content -Encoding Ascii -NoNewline -Path $markerStage -Value $expectedMarker
    $backupPath = Join-Path $stage "previous.exe"
    $createdBaseDir = $false
    $installedNewBinary = $false
    $createdMarker = $false
    try {
        if (-not (Test-Path $baseDir)) {
            New-Item -ItemType Directory -Path $baseDir | Out-Null
            $createdBaseDir = $true
        }
        if (Test-Path $exePath) {
            [IO.File]::Replace($binaryPath, $exePath, $backupPath)
        }
        else {
            [IO.File]::Move($binaryPath, $exePath)
            $installedNewBinary = $true
            if (-not $markerOwned) {
                [IO.File]::Move($markerStage, $marker)
                $createdMarker = $true
            }
        }
        Write-Output "Installed verified SportUI $tag ($Channel) at $exePath"
        Write-Output "Run it directly, or add '$baseDir' to your user PATH."
    }
    catch {
        $installError = $_
        if (Test-Path $backupPath) {
            try {
                [IO.File]::Replace($backupPath, $exePath, $null)
            }
            catch {
                $preserveStage = $true
                throw "Install failed and rollback could not restore the previous binary. Backup: $backupPath. Error: $installError"
            }
        }
        elseif ($installedNewBinary) {
            Remove-Item -LiteralPath $exePath -Force -ErrorAction SilentlyContinue
            if ($createdMarker) {
                Remove-Item -LiteralPath $marker -Force -ErrorAction SilentlyContinue
            }
            if ($createdBaseDir) {
                Remove-Item -LiteralPath $baseDir -Force -ErrorAction SilentlyContinue
            }
        }
        throw $installError
    }
}
finally {
    if (-not $preserveStage) {
        Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    }
}
