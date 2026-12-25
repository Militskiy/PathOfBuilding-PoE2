# Run from the repository root. No network, branch changes or signing material in the checkout.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $KeyDirectory,
    [Parameter(Mandatory)][string] $Output,
    [string] $Source,
    [string] $Revision = 'c14083d742bdd069946ae201381389bbcf9848dd',
    [string] $Version = 'dev',
    [string] $Fork = 'c14083d742bdd069946ae201381389bbcf9848dd',
    [string] $Upstream = 'cce19dded62c037ef570ebbcb7080dc18adb83cb',
    [string] $Bridge,
    [string] $Cache
)
$ErrorActionPreference = 'Stop'
$assistant = Split-Path -Parent $PSScriptRoot
$root = Split-Path -Parent $assistant
if (!$Source) { $Source = $root }
if (!$Bridge) { $Bridge = Join-Path $assistant 'engine\bridge.lua' }
if (!$Cache) { $Cache = Join-Path $assistant '.local\blobs' }
$Source = (Get-Item -LiteralPath $Source).FullName
$keys = (Get-Item -LiteralPath $KeyDirectory).FullName
if ($keys.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase) -or $keys -eq $root) { throw 'Keep signing keys outside the repository.' }
foreach ($pin in $Revision, $Fork, $Upstream) {
    if ($pin -cnotmatch '^[a-f0-9]{40}$') { throw 'Expected a full source commit.' }
}
$index = git -C $root ls-tree -r $Revision
if ($LASTEXITCODE) { throw 'Cannot verify source revision. Fetch its Git tree first.' }
$expected = @{}
foreach ($row in $index) {
    if ($row -cmatch '^100[0-7]{3} blob ([0-9a-f]{40})\t(LICENSE\.md|src/([^/]+|(Classes|Data|Modules|TreeData)/.+)\.lua|runtime/lua/.+\.lua)$') {
        $expected[$Matches[2]] = $Matches[1]
    }
}
if ($expected.Count -lt 1) { throw 'Empty source revision' }
# Verify Git object identity on LF-normalized inputs, including any ignored or untracked Lua.
$files = @(Get-Item -LiteralPath (Join-Path $Source 'LICENSE.md'))
$files += Get-ChildItem -LiteralPath (Join-Path $Source 'src'), (Join-Path $Source 'runtime\lua') -Recurse -Filter '*.lua' -File -Force
foreach ($file in $files) {
    $relative = $file.FullName.Substring($Source.Length+1).Replace('\','/')
    if ($relative -cnotmatch '^(LICENSE\.md|src/([^/]+|(Classes|Data|Modules|TreeData)/.+)\.lua|runtime/lua/.+\.lua)$') { continue }
    if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint -or !$expected.ContainsKey($relative)) { throw "Unexpected source $relative" }
    $bytes = [IO.File]::ReadAllBytes($file.FullName)
    $text = [Text.UTF8Encoding]::new($false,$true).GetString($bytes).Replace(([string][char]13+[char]10),[string][char]10)
    $raw = [Text.Encoding]::UTF8.GetBytes($text)
    $prefix = [Text.Encoding]::ASCII.GetBytes("blob $($raw.Length)"+[char]0)
    $gitHash = [Security.Cryptography.IncrementalHash]::CreateHash([Security.Cryptography.HashAlgorithmName]::SHA1)
    try {
        $gitHash.AppendData($prefix)
        $gitHash.AppendData($raw)
        $actual = [BitConverter]::ToString($gitHash.GetHashAndReset()).Replace('-','')
    } finally { $gitHash.Dispose() }
    if ($actual -ne $expected[$relative]) { throw "Source differs from revision at $relative" }
    $expected.Remove($relative)
}
if ($expected.Count) { throw "Incomplete engine sources, $($expected.Count) missing" }
$manifest = Join-Path $assistant 'Cargo.toml'
& cargo run --manifest-path $manifest --release --locked --example pack -- $Source $Version $Revision $Fork $Upstream $Bridge $keys $Output $Cache
if ($LASTEXITCODE) { throw 'Engine packaging failed' }
