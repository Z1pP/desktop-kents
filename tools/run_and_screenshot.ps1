# Manual QA helper: launches the built app with an isolated data directory, waits, takes a
# DPI-aware screenshot of the whole virtual desktop and stops the app.
# Usage: powershell -ExecutionPolicy Bypass -File tools/run_and_screenshot.ps1 -OutDir <dir> [-Seconds 6] [-ExtraArgs "--seed","1","--no-audio"]
param(
    [Parameter(Mandatory = $true)][string]$OutDir,
    [int]$Seconds = 6,
    [string]$Exe = "",
    [switch]$KeepRunning,
    [string]$ExtraArgs = "--seed 1 --no-audio"
)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class DpiHelper { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }
"@
[DpiHelper]::SetProcessDPIAware() | Out-Null

if ([string]::IsNullOrEmpty($Exe)) {
    $Exe = Join-Path $PSScriptRoot "..\target\debug\desktop-kents-app.exe"
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Get-Process desktop-kents-app -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 400

$argList = @("--data-dir", $OutDir) + ($ExtraArgs -split " " | Where-Object { $_ -ne "" })
$p = Start-Process -FilePath $Exe -ArgumentList $argList -PassThru -RedirectStandardOutput (Join-Path $OutDir "stdout.log") -RedirectStandardError (Join-Path $OutDir "stderr.log")
Start-Sleep -Seconds $Seconds
if ($p.HasExited) {
    Write-Output "APP EXITED EARLY code=$($p.ExitCode)"
} else {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
    $shot = Join-Path $OutDir "screen.png"
    $bmp.Save($shot, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
    Write-Output "screenshot: $shot ($($b.Width)x$($b.Height))"
    if (-not $KeepRunning) {
        Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
    }
}
