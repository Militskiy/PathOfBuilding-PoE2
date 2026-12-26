#requires -Version 7.3
# Validate a private package on Windows. The Rust harness authenticates the
# extracted files before running a second copy in a fresh temporary profile.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$EnginePublicKey,
    [Parameter(Mandatory)][string]$ReleasePublicKey,
    [string]$ExtractTo,
    [string]$AlternatePack,
    [string]$CandidateDirectory,
    [switch]$Window
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Use x64 Windows PowerShell 7.3 or later.' }
$assistant = Split-Path -Parent $PSScriptRoot
$root = Split-Path -Parent $assistant
if ((Get-Location).Path -ne $root) { throw 'Run this test from the repository root.' }
if ($CandidateDirectory -and !$AlternatePack) { throw 'The application rollback test needs -AlternatePack.' }
$zip = Get-Item -LiteralPath $Archive
if ($zip.Name -cnotmatch '^PoE2-Optimizer-[0-9]+\.[0-9]+\.[0-9]+-windows-x64\.zip$' -or
    $zip.Length -gt 150MB -or $zip.Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'Select the original Windows ZIP.'
}
$limits = @{
    'poe2-optimizer.exe'=96MB
    'baseline.pack'=32MB
    'release.p2'=16KB
    'LICENSE.md'=2MB
    'README.txt'=64KB
    'THIRD-PARTY.txt'=16MB
}
$checks = Join-Path $zip.DirectoryName 'SHA256SUMS.txt'
if ((Get-Item -LiteralPath $checks).Length -gt 2048) { throw 'Oversized checksum list.' }
$hash = @{}
foreach ($line in [IO.File]::ReadAllLines($checks)) {
    if ($line -cnotmatch '^([a-f0-9]{64})  ([A-Za-z0-9.-]+)$') { throw 'Invalid checksum line.' }
    $name = $Matches[2]
    if (($limits.Keys -cnotcontains $name -and $name -cne $zip.Name) -or $hash.ContainsKey($name)) {
        throw 'Unexpected or duplicate entry in the checksum list.'
    }
    $hash[$name] = $Matches[1]
}
if ($hash.Count -ne ($limits.Count + 1)) { throw 'Incomplete checksum list.' }
if (!$ExtractTo) { $ExtractTo = Join-Path $assistant ("target\portable-" + [Guid]::NewGuid().ToString('N')) }
$folder = [IO.Path]::GetFullPath($ExtractTo, $root)
if (Test-Path -LiteralPath $folder) { throw 'Choose an unused extraction directory.' }
$inputFile = [IO.File]::OpenRead($zip.FullName)
try {
    if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($inputFile)) -ne $hash[$zip.Name]) {
        throw 'Archive checksum failed.'
    }
    $inputFile.Position = 0
    $reader = [IO.Compression.ZipArchive]::new($inputFile,[IO.Compression.ZipArchiveMode]::Read,$true)
    try {
        $seen = @{}
        if ($reader.Entries.Count -ne $limits.Count) { throw 'Unexpected package inventory.' }
        foreach ($entry in $reader.Entries) {
            $name = $entry.FullName
            $type = ($entry.ExternalAttributes -shr 16) -band 0xf000
            if ($limits.Keys -cnotcontains $name -or $seen.ContainsKey($name) -or
                $entry.Length -lt 1 -or $entry.Length -gt $limits[$name] -or
                $type -notin 0,0x8000 -or ($entry.ExternalAttributes -band 0x410)) {
                throw 'Expected six distinct, size-bounded ordinary files at the archive root.'
            }
            $seen[$name] = $true
        }
        [IO.Directory]::CreateDirectory($folder) | Out-Null
        foreach ($entry in $reader.Entries) {
            $stream = $entry.Open()
            try {
                # Read no more than the checked uncompressed size before writing.
                $data = [byte[]]::new($entry.Length)
                $stream.ReadExactly($data,0,$data.Length)
                if ($stream.ReadByte() -ne -1 -or
                    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($data)) -ne $hash[$entry.FullName]) {
                    throw 'Extracted file checksum failed.'
                }
                $out = [IO.File]::Open((Join-Path $folder $entry.FullName),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write)
                try { $out.Write($data) } finally { $out.Dispose() }
            } finally { $stream.Dispose() }
        }
    } finally { $reader.Dispose() }
} finally { $inputFile.Dispose() }
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $folder 'poe2-optimizer.exe'))
if ($info.ProductName -cne 'PoE2 Optimizer' -or $info.OriginalFilename -cne 'poe2-optimizer.exe' -or
    $zip.Name -cne "PoE2-Optimizer-$($info.ProductVersion)-windows-x64.zip") {
    throw 'Windows product metadata does not match the archive.'
}
Write-Host "Verified archive, Windows metadata, six filenames, sizes and SHA-256 values. Extracted to $folder"
$save = @{}
foreach ($name in 'PATH','POB2_ENGINE_PUBLIC_KEY','POB2_RELEASE_PUBLIC_KEY','POB2_TEST_RELEASE','POB2_TEST_ALTERNATE','POB2_TEST_CANDIDATE') {
    $save[$name] = [Environment]::GetEnvironmentVariable($name)
}
try {
    if (Test-Path -LiteralPath 'C:\msys64\mingw64\bin\windres.exe') {
        $env:PATH = "C:\msys64\mingw64\bin;C:\msys64\usr\bin;$env:PATH"
    }
    $env:POB2_ENGINE_PUBLIC_KEY = [IO.File]::ReadAllText((Get-Item -LiteralPath $EnginePublicKey).FullName).Trim()
    $env:POB2_RELEASE_PUBLIC_KEY = [IO.File]::ReadAllText((Get-Item -LiteralPath $ReleasePublicKey).FullName).Trim()
    if ($env:POB2_ENGINE_PUBLIC_KEY -cnotmatch '^[a-f0-9]{64}$' -or
        $env:POB2_RELEASE_PUBLIC_KEY -cnotmatch '^[a-f0-9]{64}$' -or
        $env:POB2_ENGINE_PUBLIC_KEY -eq $env:POB2_RELEASE_PUBLIC_KEY) { throw 'Expected two distinct public key files.' }
    $env:POB2_TEST_RELEASE = $folder
    $cases = @('offline_package')
    if ($AlternatePack) {
        $env:POB2_TEST_ALTERNATE = (Get-Item -LiteralPath $AlternatePack).FullName
        $cases += 'engine_recovery'
    }
    if ($CandidateDirectory) {
        $env:POB2_TEST_CANDIDATE = (Get-Item -LiteralPath $CandidateDirectory).FullName
        $cases += 'application_pair'
    }
    if ($Window) { $cases += 'native_window' }
    cargo test --manifest-path "$assistant\Cargo.toml" --locked --offline --lib roster_to_saved_build_to_one_action_sync -- --ignored --nocapture
    if ($LASTEXITCODE) { throw 'Synthetic desktop sync failed.' }
    cargo test --manifest-path "$assistant\Cargo.toml" --locked --offline --test portable -- --ignored --nocapture --test-threads=1 @cases
    if ($LASTEXITCODE) { throw 'Portable verification failed.' }
} finally {
    foreach ($name in $save.Keys) { [Environment]::SetEnvironmentVariable($name,$save[$name]) }
}
