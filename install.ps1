[CmdletBinding()]
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string] $Tag
)

$ErrorActionPreference = 'Stop'
if ($Tag -cnotmatch '\Av[0-9]+\.[0-9]+\.[0-9]+\z') {
    throw 'Usage: .\install.ps1 vMAJOR.MINOR.PATCH'
}
if ([version] $Tag.Substring(1) -lt [version] '0.3.0') {
    throw 'This installer needs McpWiz 0.3.0 or later.'
}
$target = switch ($env:PROCESSOR_ARCHITECTURE) {
    'AMD64' { 'x86_64-pc-windows-msvc' }
    'ARM64' { 'aarch64-pc-windows-msvc' }
}
if ($env:OS -ne 'Windows_NT' -or $env:PROCESSOR_ARCHITEW6432 -or !$target) {
    throw 'McpWiz requires 64-bit PowerShell on Windows for this installer.'
}

$version = $Tag.Substring(1)
$archive = "mcpwiz-$version-$target.zip"
$release = "https://github.com/BatchRouter/McpWiz/releases/download/$Tag"
$directory = Join-Path $env:LOCALAPPDATA 'McpWiz'
$names = @('mcpwiz', 'mwz')
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('mcpwiz-install-' + [Guid]::NewGuid().ToString('N'))
$staged = @{}
$previous = @{}
$installationLock = $null

function Receive-ReleaseFile([string] $Url, [string] $Path) {
    curl.exe -q --proto '=https' --proto-redir '=https' --fail --silent --show-error `
        --location --retry 3 --output $Path $Url
    if ($LASTEXITCODE -ne 0) {
        throw "Could not download $Url"
    }
}

function Get-ArchiveDigest([string] $Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $sha256 = [Security.Cryptography.SHA256]::Create()
        try {
            [BitConverter]::ToString($sha256.ComputeHash($stream)).Replace('-', '')
        } finally {
            $sha256.Dispose()
        }
    } finally {
        $stream.Dispose()
    }
}

New-Item -ItemType Directory -Path $scratch | Out-Null
try {
    $checksums = Join-Path $scratch 'SHA256SUMS'
    Receive-ReleaseFile "$release/SHA256SUMS" $checksums
    $name = [regex]::Escape($archive)
    $records = @(Select-String -CaseSensitive -LiteralPath $checksums -Pattern "[ \t]+$name\z")
    if ($records.Count -ne 1 -or $records[0].Line -cnotmatch "\A([0-9a-f]{64})[ \t]+$name\z") {
        throw "Invalid or missing checksum for $archive."
    }
    $digest = $Matches[1]
    $download = Join-Path $scratch $archive
    Receive-ReleaseFile "$release/$archive" $download
    if ((Get-ArchiveDigest $download) -ne $digest) {
        throw "Checksum mismatch for $archive."
    }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory($download, $scratch)
    foreach ($name in $names) {
        $binary = Join-Path $scratch "$name.exe"
        $reported = & $binary --version
        if ($LASTEXITCODE -ne 0 -or $reported -cne "$name $version") {
            throw "The downloaded executable did not report $name $version."
        }
        $destination = Join-Path $directory "$name.exe"
        if ([IO.Directory]::Exists($destination)) {
            throw "The installation destination $destination is a directory."
        }
    }

    New-Item -ItemType Directory -Path $directory -Force | Out-Null
    $installationLock = [IO.File]::Open(
        (Join-Path $directory '.install.lock'), [IO.FileMode]::OpenOrCreate,
        [IO.FileAccess]::Write, [IO.FileShare]::None
    )
    foreach ($name in $names) {
        $staged[$name] = Join-Path $directory ('.mcpwiz-' + [Guid]::NewGuid().ToString('N') + '.tmp')
        Copy-Item -LiteralPath (Join-Path $scratch "$name.exe") -Destination $staged[$name]
    }
    $installed = @()
    try {
        foreach ($name in $names) {
            $destination = Join-Path $directory "$name.exe"
            if ([IO.File]::Exists($destination)) {
                $previous[$name] = "$($staged[$name]).previous"
                [IO.File]::Replace($staged[$name], $destination, $previous[$name])
            } else {
                [IO.File]::Move($staged[$name], $destination)
            }
            $installed += $name
        }
    } catch {
        foreach ($name in $installed) {
            $destination = Join-Path $directory "$name.exe"
            if ($previous.ContainsKey($name)) {
                [IO.File]::Replace($previous[$name], $destination, [NullString]::Value)
            } else {
                [IO.File]::Delete($destination)
            }
        }
        throw
    }
    foreach ($file in $previous.Values) {
        Remove-Item -LiteralPath $file
    }
    foreach ($name in $names) {
        Write-Output "Installed $(Join-Path $directory "$name.exe")"
    }

    $programs = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
    New-Item -ItemType Directory -Path $programs -Force | Out-Null
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut((Join-Path $programs 'McpWiz.lnk'))
    $shortcut.TargetPath = Join-Path $directory 'mwz.exe'
    $shortcut.Arguments = 'desktop'
    $shortcut.WorkingDirectory = $directory
    $shortcut.Description = 'Open McpWiz'
    $shortcut.Save()
} finally {
    if ($installationLock) { $installationLock.Dispose() }
    Remove-Item -LiteralPath $scratch -Recurse -Force
    foreach ($file in $staged.Values) {
        if (Test-Path -LiteralPath $file) {
            Remove-Item -LiteralPath $file -Force
        }
    }
}
