#requires -Version 7.3
# Build one local x64 package. Never publishes, discovers player files or opens a browser.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$KeyDirectory,
    [Parameter(Mandatory)][string]$ReleaseKeyDirectory,
    [string]$OutputDirectory,
    [string]$TargetDirectory,
    [string]$Baseline,
    [string]$Cache,
    [switch]$Offline
)
$ErrorActionPreference='Stop'
$assistant=Split-Path -Parent $PSScriptRoot
$root=Split-Path -Parent $assistant
if (!$OutputDirectory){$OutputDirectory=Join-Path $assistant 'dist'}
if (!$TargetDirectory){$TargetDirectory=Join-Path $assistant 'target\package'}
$target=[IO.Path]::GetFullPath($TargetDirectory)
$output=[IO.Path]::GetFullPath($OutputDirectory)
$keys=(Get-Item -LiteralPath $KeyDirectory).FullName
$releaseKeys=(Get-Item -LiteralPath $ReleaseKeyDirectory).FullName
foreach ($key in $keys,$releaseKeys){
    foreach ($dir in $root,$output,$target){
        if ($key -eq $dir -or $key.StartsWith("$dir\",[StringComparison]::OrdinalIgnoreCase) -or $dir.StartsWith("$key\",[StringComparison]::OrdinalIgnoreCase)){
            throw 'Keep both signing directories away from the checkout, build cache and package.'
        }
    }
}
if ($keys -eq $releaseKeys){throw 'Use distinct signing keys.'}
if (Test-Path -LiteralPath $output){
    $folder=Get-Item -LiteralPath $output -Force
    if (!$folder.PSIsContainer -or $folder.Attributes -band [IO.FileAttributes]::ReparsePoint -or (Get-ChildItem -LiteralPath $output -Force|Select-Object -First 1)) {
        throw 'Choose a new or empty ordinary output directory.'
    }
}
$prior=@{}
foreach($name in 'PATH','CARGO_ENCODED_RUSTFLAGS','CARGO_TARGET_DIR','CARGO_NET_OFFLINE','CFLAGS','POB2_ENGINE_PUBLIC_KEY','POB2_RELEASE_PUBLIC_KEY','POB2_RELEASE_ORIGIN','POB2_EXPECT_INVENTORY'){
    $prior[$name]=[Environment]::GetEnvironmentVariable($name)
}
try {
    if (!$IsWindows -or ![Environment]::Is64BitProcess){throw 'Run in Windows x64 PowerShell.'}
    if (Test-Path -LiteralPath 'C:\msys64\mingw64\bin\windres.exe') {
        $env:PATH="C:\msys64\mingw64\bin;C:\msys64\usr\bin;$env:PATH"
    }
    $tool=rustc -vV
    if ($LASTEXITCODE -or $tool -notcontains 'host: x86_64-pc-windows-gnu' -or $tool -notcontains 'release: 1.100.0'){throw 'Use Rust 1.100.0 x86_64-pc-windows-gnu.'}
    foreach($name in 'gcc.exe','windres.exe','make.exe','objdump.exe'){Get-Command $name -CommandType Application -ErrorAction Stop |Out-Null}
    if($Offline){$env:CARGO_NET_OFFLINE='true'}
    $env:POB2_ENGINE_PUBLIC_KEY=[IO.File]::ReadAllText("$keys\public.hex").Trim()
    $env:POB2_RELEASE_PUBLIC_KEY=[IO.File]::ReadAllText("$releaseKeys\public.hex").Trim()
    $env:POB2_RELEASE_ORIGIN=$null
    $env:POB2_EXPECT_INVENTORY='1'
    if ($env:POB2_ENGINE_PUBLIC_KEY -eq $env:POB2_RELEASE_PUBLIC_KEY -or
        $env:POB2_ENGINE_PUBLIC_KEY -cnotmatch '^[0-9a-f]{64}$' -or
        $env:POB2_RELEASE_PUBLIC_KEY -cnotmatch '^[0-9a-f]{64}$'){throw 'Invalid public verification keys.'}
    $env:CARGO_TARGET_DIR=$target
    $flags=@("--remap-path-prefix=$env:USERPROFILE=home")
    if ($env:CARGO_HOME){$flags+="--remap-path-prefix=$env:CARGO_HOME=cargo"}
    $flags+=@("--remap-path-prefix=$target=target","--remap-path-prefix=$root=repo",'-C','link-arg=-Wl,--no-insert-timestamp')
    $env:CARGO_ENCODED_RUSTFLAGS=$flags -join [char]31
    $env:CFLAGS="-ffile-prefix-map=$($env:USERPROFILE)=home -ffile-prefix-map=$($env:USERPROFILE.Replace('\','/'))=home"
    $manifest=Join-Path $assistant 'Cargo.toml'
    $bin=Join-Path $target 'release'
    $staging=Join-Path $target ('package-'+[Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($staging)|Out-Null
    cargo build --manifest-path $manifest --locked --release --example pack --example release --bin poe2-optimizer
    if ($LASTEXITCODE){throw 'Release build failed.'}
    if ($Baseline){
        Copy-Item -LiteralPath $Baseline -Destination "$staging\baseline.pack"
    }else{
        & "$PSScriptRoot\New-EnginePack.ps1" -KeyDirectory $keys -Output "$staging\baseline.pack" -Cache $Cache
    }
    Copy-Item -LiteralPath "$bin\poe2-optimizer.exe" -Destination $staging
    foreach($entry in @(@("$assistant\PORTABLE.txt",'README.txt'),@("$root\LICENSE.md",'LICENSE.md'))){
        $text=[IO.File]::ReadAllText($entry[0]).Replace([string][char]13,'')
        [IO.File]::WriteAllText((Join-Path $staging $entry[1]),$text,[Text.UTF8Encoding]::new($false))
    }
    & "$PSScriptRoot\New-Notices.ps1" -Output "$staging\THIRD-PARTY.txt"
    $signed=& "$bin\examples\release.exe" $staging application $releaseKeys
    if ($LASTEXITCODE){throw 'Cannot sign this package.'}
    $index=$signed | ConvertFrom-Json
    $files=@('LICENSE.md','README.txt','THIRD-PARTY.txt','baseline.pack','poe2-optimizer.exe','release.p2')
    if ((Get-ChildItem -LiteralPath $staging -Force).Count -ne $files.Count){throw 'Unexpected file in package.'}
    # The Windows TLS dependency contains the literal PEM guard names in an error.
    # Check for key material and for each actual signing seed in common encodings.
    $seeds=foreach($secret in "$keys\secret.key","$releaseKeys\secret.key"){
        $seed=[IO.File]::ReadAllBytes($secret)
        if ($seed.Length -ne 32){throw 'Unexpected signing seed size.'}
        [Text.Encoding]::Latin1.GetString($seed)
        [Convert]::ToHexString($seed)
        [Convert]::ToBase64String($seed)
        [Array]::Clear($seed)
    }
    $inventory=foreach ($name in $files){
        $path=Join-Path $staging $name
        $entry=Get-Item -LiteralPath $path -Force
        if ($entry.PSIsContainer -or $entry.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Links or subdirectories in package.'}
        $data=[IO.File]::ReadAllBytes($path)
        foreach($encoding in [Text.Encoding]::Latin1,[Text.Encoding]::Unicode) {
            $text=$encoding.GetString($data)
            if ([regex]::IsMatch($text,'-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----\s*[A-Za-z0-9+/]{20}')){throw "PEM key in $name."}
            foreach($needle in @($env:USERPROFILE,$root,$target,$keys,$releaseKeys,'C:\Users\','C:/Users/')+$seeds){
                if ($needle -and $text.Contains($needle,[StringComparison]::OrdinalIgnoreCase)){throw "Private path or credential in $name."}
            }
        }
        "$((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant())  $name"
    }
    $program=Join-Path $staging 'poe2-optimizer.exe'
    $info=[Diagnostics.FileVersionInfo]::GetVersionInfo($program)
    if ($info.ProductName -cne 'PoE2 Optimizer' -or $info.FileDescription -cne 'PoE2 Optimizer' -or
        $info.OriginalFilename -cne 'poe2-optimizer.exe' -or $info.ProductVersion -cne $index.release.application -or
        $info.FileVersion -cne $index.release.application){throw 'Windows metadata differs from the signed application.'}
    $pe=& objdump -p $program
    if($LASTEXITCODE -or !($pe -match 'file format pei-x86-64')){throw 'Wrong executable format.'}
    $dll=@($pe|Select-String 'DLL Name:\s*(\S+)'|ForEach-Object {$_.Matches[0].Groups[1].Value.ToLowerInvariant()}|Sort-Object -Unique)
    if (!$dll.Count){throw 'No Windows imports found.'}
    foreach($name in $dll){
        if ($name -notmatch '^api-ms-win-' -and !(Test-Path -LiteralPath "$env:SystemRoot\System32\$name" -PathType Leaf)){throw "Unexpected runtime dependency $name."}
    }
    $self=& $program --self-test
    if ($LASTEXITCODE -or (($self|ConvertFrom-Json).result.life -join ',') -ne '71,101,71'){throw 'The packaged calculator failed verification.'}
    [IO.Directory]::CreateDirectory($output)|Out-Null
    $archive=Join-Path $output "PoE2-Optimizer-$($index.release.application)-windows-x64.zip"
    $temporary="$archive.partial"
    $writer=[IO.Compression.ZipFile]::Open($temporary,[IO.Compression.ZipArchiveMode]::Create)
    try{
        foreach ($name in $files) {
            $entry=$writer.CreateEntry($name,[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime=[DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
            $destination=$entry.Open()
            try {
                $source=[IO.File]::OpenRead((Join-Path $staging $name))
                try {$source.CopyTo($destination)}finally{$source.Dispose()}
            }finally{$destination.Dispose()}
        }
    }finally{$writer.Dispose()}
    [IO.File]::Move($temporary,$archive)
    $sum=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    $inventory+="$sum  $([IO.Path]::GetFileName($archive))"
    [IO.File]::WriteAllLines("$output\SHA256SUMS.txt",$inventory,[Text.UTF8Encoding]::new($false))
    Write-Host "Verified Windows x64 package. $($dll.Count) system imports. SHA-256 $sum"
    [PSCustomObject]@{Archive=$archive;Check=$index.receipt;Engine=$index.release.engine.source;Size=(Get-Item -LiteralPath $archive).Length}
}finally{
    foreach($name in $prior.Keys){[Environment]::SetEnvironmentVariable($name,$prior[$name])}
}
