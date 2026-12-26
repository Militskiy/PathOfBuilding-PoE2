#requires -Version 7.3
# Build the local notices from the exact Windows Cargo graph, including build tools.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Output)
$ErrorActionPreference='Stop'
$assistant=Split-Path -Parent $PSScriptRoot
$meta=cargo metadata --manifest-path "$assistant\Cargo.toml" --format-version 1 --offline --locked --filter-platform x86_64-pc-windows-gnu
if ($LASTEXITCODE) {throw 'Resolve the locked Windows dependencies first.'}
$packages=($meta | ConvertFrom-Json -AsHashtable -Depth 100).packages | Where-Object source | Sort-Object name, version
if (!$packages.Count){throw 'Empty dependency graph'}
$parts=[Collections.Generic.List[string]]::new()
$contents=[Collections.Specialized.OrderedDictionary]::new()
function Add-NoticeText([string]$Name,[string]$Text){
    $Text=$Text.Replace([string][char]13,'').Trim()
    if (!$Text){throw "Empty notice for $Name"}
    $hash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Text)))
    if (!$contents.Contains($hash)){
        $contents.Add($hash,@{ Text=$Text; Names=[Collections.Generic.List[string]]::new() })
    }
    $contents[$hash].Names.Add($Name)
}
function Add-NoticeFile([string]$Name,[string]$File){
    if (!(Test-Path -LiteralPath $File -PathType Leaf)){throw "Missing notice for $Name"}
    Add-NoticeText $Name ([IO.File]::ReadAllText($File,[Text.UTF8Encoding]::new($false,$true)))
}
function Get-CrateDirectory([string]$Name){
    $p=@($packages|Where-Object name -EQ $Name)
    if ($p.Count -ne 1){throw "Review license selection for $Name"}
    return Split-Path -Parent $p[0].manifest_path
}
$parts.Add("PoE2 Optimizer | Windows x64 | third-party notices")
$parts.Add("This product isn't affiliated with or endorsed by Grinding Gear Games in any way.")
$parts.Add("The complete Path of Building Community license and bundled notices are in LICENSE.md. The fork uses its Lua calculation and import sources, plus an independent Rust interface.")
$parts.Add("The Instant Buyout filter adapter includes work from Exiled Exchange 2, revision a025aebee21c7cda8076186806df482bba791204. No external overlay is required.")
$parts.Add("Crafting uses a local projection of Grinding Gear Games data via RePoE for PoE2 1.0.1.2.2 (https://repoe-fork.github.io/poe2/) and the fork's Essence definitions. Review upstream terms before any distribution.")
$parts.Add("Ordinary modifier weight profiles include community data from PoE2DB (https://poe2db.tw/) as compiled by Stanis$([char]0x0142)aw Borkowski in ExilePact2 on 24 Dec 2026, https://github.com/S-Borkowski/ExilePact2/tree/4b288edff92b11f6c2934fe3356b05451aca98a3/apps/crafting-helper/data/classes . Derived profiles match the reviewed RePoE catalog and apply placeholder replacements and documented patch adjustments. PoE2DB wiki attribution CC BY-NC-SA 3.0 https://creativecommons.org/licenses/by-nc-sa/3.0/ . See the source links in each report. Private, non-commercial build.")
$parts.Add("Community estimates use Craft of Exile 2 observations available through ExilePact2 (https://github.com/S-Borkowski/ExilePact2, weight table 5451802e9ef8b02775a42e5c471bcd03443c7b7f) and a separate inference from POE2_HTC (https://github.com/Dboire9/POE2_HTC, research notes 1628beb21df422e5f41186d5d6750b1fada4d948). The planner implements its own rules. No official relative weights are claimed.")
$parts.Add("Worked prices and Greatsword examples are supplied scenarios, including a Conquerors of Wraeclast snapshot from 25 December 2026. They are separate from the current league cache.")
Add-NoticeFile 'RePoE and generated data' "$assistant\third_party\RePoE.LICENSE"
Add-NoticeFile 'ExilePact2' "$assistant\third_party\ExilePact2.LICENSE"
Add-NoticeFile 'POE2_HTC research source' "$assistant\third_party\POE2_HTC.LICENSE"
$parts.Add("The desktop uses installed Windows fonts and the built-in epaint fallback fonts. Its artwork and icon were created for this application.")
$parts.Add("SQLite is embedded using libsqlite3-sys. SQLite source is dedicated to the public domain. See https://sqlite.org/copyright.html.")
$parts.Add("The following list covers $($packages.Count) locked Cargo packages for the Windows target, including optional development and build dependencies. Where offered, use the Apache-2.0 option in place of GPL-2.0-only. Identical texts appear once with all relevant names.")
Add-NoticeFile 'Exiled Exchange 2' "$assistant\third_party\Exiled-Exchange-2.LICENSE"
Add-NoticeFile 'LuaJIT and Lua, egui family, AccessKit, profiling and clipboard-win' "$assistant\third_party\Desktop-NOTICES.txt"
Add-NoticeFile 'Embedded LuaJIT and Lua' "$(Get-CrateDirectory luajit-src)\luajit2\COPYRIGHT"
$fonts=Join-Path (Get-CrateDirectory epaint_default_fonts) 'fonts'
foreach ($name in 'Hack-Regular.txt','OFL.txt','UFL.txt','egui-icons.txt','emoji-icon-font-mit-license.txt'){
    Add-NoticeFile "egui font notices ($name)" (Join-Path $fonts $name)
}
$sys=rustc --print sysroot
if ($LASTEXITCODE){throw 'Rust installation missing'}
$docs=Join-Path $sys 'share\doc\rust'
$library=[IO.File]::ReadAllText("$docs\COPYRIGHT-library.html")
$plain=[Net.WebUtility]::HtmlDecode(($library -replace '<[^>]*>',''))
Add-NoticeText 'Rust standard library' $plain
$mingw=Split-Path -Parent (Split-Path -Parent (Get-Command gcc.exe -CommandType Application |Select-Object -First 1).Source)
foreach($file in 'crt\COPYING','crt\COPYING.MinGW-w64-runtime.txt','crt\COPYING.MinGW-w64.txt','libgcc\COPYING.RUNTIME','libgcc\COPYING3','winpthreads\COPYING'){
    Add-NoticeFile "MinGW-w64 $file" (Join-Path "$mingw\share\licenses" $file)
}
$apache=Join-Path (Get-CrateDirectory winapi) 'LICENSE-APACHE'
$parts.Add("Cargo inventory")
foreach($pkg in $packages){
    $name=$pkg.name
    $label="$name $($pkg.version)"
    if (!$pkg.license){throw "Review nonstandard license for $name"}
    $parts.Add("$label | $($pkg.license) | $($pkg.repository)")
    $dir=Split-Path -Parent $pkg.manifest_path
    $files=@(Get-ChildItem -LiteralPath $dir -File | Where-Object Name -Match '^(LICEN[CS]E|COPYRIGHT|COPYING|NOTICE)' | Sort-Object Name)
    if ($files.Count){
        foreach($file in $files){Add-NoticeFile "$label $($file.Name)" $file.FullName}
        continue
    }
    switch -Regex ($name) {
        '^accesskit_winit$' {Add-NoticeFile "$label | Copyright 2022 The AccessKit Authors. All rights reserved." $apache}
        '^(gl_generator|khronos_api)$' {Add-NoticeFile "$label | OpenGL registry. Copyright (c) 2013-2018 The Khronos Group Inc." $apache}
        '^mlua-sys$' {Add-NoticeFile $label (Join-Path (Get-CrateDirectory mlua) 'LICENSE')}
        '^winapi-x86_64-pc-windows-gnu$' {Add-NoticeFile $label $apache}
        '^(accesskit(_consumer|_windows)?|clipboard-win|ecolor|eframe|egui(-winit|_glow)?|emath|epaint(_default_fonts)?|profiling)$' {
            $parts.Add("See the desktop component notices above or below for $label.")
        }
        default{throw "Review missing notice for $name"}
    }
}
foreach($entry in $contents.Values){
    $parts.Add('===== '+($entry.Names -join ', ')+' =====')
    $parts.Add($entry.Text)
}
$text=($parts -join ([string][char]10+[char]10))+[char]10
[IO.File]::WriteAllText([IO.Path]::GetFullPath($Output),$text,[Text.UTF8Encoding]::new($false))
Write-Host "Notices cover $($packages.Count) dependencies and $($contents.Count) distinct texts."
