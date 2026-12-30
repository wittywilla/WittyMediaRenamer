# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors

<#
.SYNOPSIS
  Makes the Windows installer (.msi) from the portable folder scripts/package.py made.
.DESCRIPTION
  Needs the WiX Toolset, on the PATH or at $env:WIX_EXE, with its extension:
    dotnet tool install --tool-path <folder> wix --version 6.0.2
    wix extension add -g WixToolset.UI.wixext/6.0.2
.EXAMPLE
  packaging\windows\build-msi.ps1 -Version 2026.12.30-testing.10 -PackageDir target\portable\WittyMediaRenamer-2026.12.30-testing.10-windows-amd64
#>
param(
  [Parameter(Mandatory)][string]$Version,
  [Parameter(Mandatory)][string]$PackageDir,
  [ValidateSet("amd64", "arm64")][string]$Arch = "amd64",
  [string]$OutDir = "installers"
)
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot
$icons = Resolve-Path (Join-Path $here "..\..\assets\icon")
$wix = if ($env:WIX_EXE) { $env:WIX_EXE } elseif (Get-Command wix -ErrorAction SilentlyContinue) { "wix" } else { throw "The WiX Toolset is not installed: see the top of this script." }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$msi = & (Join-Path $here "msi-version.ps1") -Version $Version

$pkg = Join-Path ([IO.Path]::GetTempPath()) ("wmr-msi-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Force $pkg | Out-Null
try {
  Copy-Item -Recurse -Force (Join-Path $PackageDir "*") $pkg
  # An installed copy keeps its settings in the account's app data, not beside the program.
  [IO.File]::WriteAllText((Join-Path $pkg "package-info.json"), '{"product":"WittyMediaRenamer","kind":"msi"}' + "`n")
  $out = Join-Path $OutDir "WittyMediaRenamer-$Version-windows-$Arch.msi"
  & $wix build (Join-Path $here "WittyMediaRenamer.wxs") (Join-Path $here "WittyUI.wxs") `
    -arch $(if ($Arch -eq "arm64") { "arm64" } else { "x64" }) `
    -d "Version=$($msi.Version)" -d "KindEnd=$($msi.KindEnd)" -d "DisplayVersion=$Version" `
    -bindpath "pkg=$pkg" -bindpath "res=$icons" -ext WixToolset.UI.wixext -o $out
  if ($LASTEXITCODE -ne 0) { throw "wix build failed" }
  Remove-Item -Force -ErrorAction SilentlyContinue ($out -replace '\.msi$', '.wixpdb')
  Write-Host "   -> $out"
} finally {
  Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $pkg
}
