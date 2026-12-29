# Writes licenses\THIRD-PARTY-LICENSES.txt: the licence
# text and copyright line of every Rust crate NimbleBar is built from, and
# of the icon font built into nimblebar.exe. Run it again whenever
# Cargo.lock changes, and commit the result:
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File dev\licenses.ps1
#
# (-ExecutionPolicy Bypass only lets this one unsigned script run.)
# It reads the crates' own licence files from cargo's download folder, so
# build once first. Nothing is fetched and nothing else is written.
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$target = 'x86_64-pc-windows-msvc'

# The dependency tree, one crate per line with its depth in front.
$tree = cmd /c "cargo tree --locked --no-dedupe -e normal,build --target $target --prefix depth --format `"|{p}|{l}|{r}`" 2>nul"
if (-not $tree) { Write-Error 'cargo tree printed nothing'; exit 1 }
$ErrorActionPreference = 'Stop'

$crates = @{}        # "name version" -> licence expression, repository, linked
$macroDepth = -1     # depth of the proc-macro we are inside, or -1
foreach ($line in $tree) {
    if ($line -notmatch '^(\d+)\|(\S+) v(\S+)([^|]*)\|([^|]*)\|(.*)$') { continue }
    $depth = [int]$Matches[1]
    $name = $Matches[2]; $version = $Matches[3]; $kind = $Matches[4]
    $licence = $Matches[5].Trim(); $repo = $Matches[6].Trim()
    if ($depth -eq 0) { continue }                       # NimbleBar itself
    $key = "$name $version"
    $isMacro = $kind.Contains('proc-macro')
    if ($macroDepth -ge 0 -and $depth -le $macroDepth) { $macroDepth = -1 }
    $buildOnly = $isMacro -or $macroDepth -ge 0
    if ($isMacro -and $macroDepth -lt 0) { $macroDepth = $depth }
    if (-not $crates.ContainsKey($key)) {
        $crates[$key] = @{ Name = $name; Version = $version; Licence = $licence; Repo = $repo; Linked = $false }
    }
    if (-not $buildOnly) { $crates[$key].Linked = $true }
}

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$texts = @{}         # licence text -> list of "crate version: file"
$order = New-Object System.Collections.ArrayList
function Add-Text([string]$text, [string]$from) {
    $t = ($text -replace "`r`n", "`n" -replace "`r", "`n").Trim("`n")
    $t = (($t -split "`n") | ForEach-Object { $_.TrimEnd() }) -join "`n"
    if (-not $texts.ContainsKey($t)) { $texts[$t] = New-Object System.Collections.ArrayList; [void]$order.Add($t) }
    [void]$texts[$t].Add($from)
}

$out = New-Object System.Text.StringBuilder
function Say([string]$s) { [void]$out.Append($s).Append("`n") }

Say 'Third-party licences'
Say '===================='
Say ''
Say 'NimbleBar is built from the Rust crates listed here and from the Rust'
Say 'standard library, and nimblebar.exe carries the Material Design Icons font.'
Say 'This file holds the licence text and copyright line of each. It is written'
Say 'by dev\licenses.ps1 from the crates'' own licence files: do not edit it by'
Say 'hand. THIRD-PARTY-NOTICES.md is the short version, with the other credits.'
Say ''
Say 'Rust crates'
Say '-----------'
Say ''
foreach ($key in ($crates.Keys | Sort-Object)) {
    $c = $crates[$key]
    $where = if ($c.Linked) { 'part of the programs' } else { 'used while building only' }
    Say "$key"
    Say "    licence: $($c.Licence)"
    if ($c.Repo) { Say "    source:  $($c.Repo)" }
    Say "    $where"
    $dir = Get-ChildItem (Join-Path $cargoHome 'registry\src') -Directory | ForEach-Object { Join-Path $_.FullName "$($c.Name)-$($c.Version)" } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $dir) { Write-Error "no downloaded source for $key under $cargoHome; run cargo build first"; exit 1 }
    $files = Get-ChildItem $dir -File | Where-Object { $_.Name -match '^(licen[sc]e|copying|unlicense|notice)' } | Sort-Object Name
    if (-not $files) { Write-Error "$key has no licence file"; exit 1 }
    foreach ($f in $files) { Add-Text ([IO.File]::ReadAllText($f.FullName)) "$key ($($f.Name))" }
}
Say ''
Say 'The Rust standard library'
Say '-------------------------'
Say ''
Say 'Both programs include parts of the Rust standard library, which is'
Say 'licensed under the MIT licence or the Apache License 2.0, at your choice.'
Say 'Copyright: The Rust Project Developers and the authors of the libraries it'
Say 'includes. Their notices are in COPYRIGHT-library.html, which comes with'
Say 'every Rust toolchain (share\doc\rust) and is in the licenses folder of a'
Say 'NimbleBar release zip, for the toolchain that built it.'
Say ''
Say 'Material Design Icons'
Say '---------------------'
Say ''
$ver = (Select-String -Path 'assets\mdi\_variables.scss' -Pattern 'mdi-version:\s*"([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
$left = (Get-Content 'assets\mdi\removed-icons.txt' | Where-Object { $_.Trim() -and -not $_.StartsWith('#') }).Count
Say "The Material Design Icons webfont, version $ver, by Pictogrammers"
Say '(https://pictogrammers.com/library/mdi/), is built into nimblebar.exe.'
Say "NimbleBar changed it: $left icons that are the logos and characters of"
Say 'other companies, products and projects are left out.'
Say 'The other icons are unchanged. Its licence file is below;'
Say 'the Apache License 2.0 it names is the text given below for the crates.'
Add-Text ([IO.File]::ReadAllText((Join-Path $root 'assets\mdi\LICENSE'))) 'Material Design Icons (assets/mdi/LICENSE)'
Say ''
Say 'Licence texts'
Say '-------------'
foreach ($t in $order) {
    Say ''
    Say ('-' * 76)
    Say 'As shipped with:'
    foreach ($from in $texts[$t]) { Say "  $from" }
    Say ('-' * 76)
    Say ''
    Say $t
}

[IO.File]::WriteAllText((Join-Path $root 'licenses\THIRD-PARTY-LICENSES.txt'), $out.ToString(), (New-Object System.Text.UTF8Encoding($false)))
Write-Output "wrote licenses\THIRD-PARTY-LICENSES.txt: $($crates.Count) crates, $($order.Count) licence texts"
