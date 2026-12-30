# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors

<#
.SYNOPSIS
  Installs an .msi for this account and for everyone, opens the app, takes a picture, and removes it again.
.DESCRIPTION
  For a machine that is thrown away after. Settings have to be outside the program's folder and stay.
#>
param([Parameter(Mandatory)][string]$Msi, [Parameter(Mandatory)][string]$Shot)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force (Split-Path $Shot) | Out-Null
$data = Join-Path $env:APPDATA "WittyWilla\WittyMediaRenamer"

function Invoke-Msi([string[]]$words) {
  $log = Join-Path $env:RUNNER_TEMP "msi.log"
  $p = Start-Process msiexec -ArgumentList ($words + @("/qn", "/norestart", "/l*v", "`"$log`"")) -Wait -PassThru
  if ($p.ExitCode -ne 0) { Get-Content $log -Tail 60; throw "msiexec $words ended with $($p.ExitCode)" }
}

foreach ($me in $true, $false) {
  $scope = if ($me) { "MSIINSTALLPERUSER=1" } else { 'MSIINSTALLPERUSER=""' }
  $dir = if ($me) { "$env:LOCALAPPDATA\Programs\WittyMediaRenamer" } else { "$env:ProgramFiles\WittyMediaRenamer" }
  Invoke-Msi @("/i", "`"$Msi`"", $scope, "DESKTOPSHORTCUT=1", "ADDTOPATH=1")
  # The .com is the one for terminals, and is found first.
  $said = & "$dir\wittymediarenamer.com" --version
  if ("$said" -notmatch "wittymediarenamer") { throw "It said: $said" }
  Write-Host $said
  $menu = if ($me) { "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" } else { "$env:ProgramData\Microsoft\Windows\Start Menu\Programs" }
  if (-not (Test-Path "$menu\WittyMediaRenamer.lnk")) { throw "It isn't in the Start menu" }
  if ($me) {
    $p = Start-Process "$dir\wittymediarenamer.exe" -PassThru
    Start-Sleep 12
    if ($p.HasExited) {
      Get-ChildItem $data -Recurse -Filter *.txt -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Tail 40 }
      throw "The window closed by itself with $($p.ExitCode)"
    }
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $pic = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($pic).CopyFromScreen(0, 0, 0, 0, $pic.Size)
    $pic.Save((Join-Path (Get-Location) $Shot))
    Stop-Process -Id $p.Id
    $p.WaitForExit()
  }
  Invoke-Msi @("/x", "`"$Msi`"")
  if (Test-Path $dir) { Get-ChildItem -Recurse $dir; throw "$dir is still there" }
  if (-not (Test-Path $data)) { Get-ChildItem $env:APPDATA; throw "The settings aren't in $data" }
}
Write-Host "All good"
