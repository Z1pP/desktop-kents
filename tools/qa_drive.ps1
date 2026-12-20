# Manual/automated QA driver: launches the overlay app, performs a scripted sequence of real
# mouse actions (SetCursorPos / mouse_event) and takes DPI-aware screenshots.
# Actions (semicolon separated):
#   wait:1.5        pause
#   move:x,y        move the cursor (physical virtual-screen pixels)
#   click           left click (down + up)
#   down / up       left button down / up separately (for drags)
#   rclick          right click
#   wheel:3         mouse wheel (positive = up)
#   shot:name       DPI-aware screenshot saved as <OutDir>\name.png
# Usage:
#   powershell -ExecutionPolicy Bypass -File tools/qa_drive.ps1 -OutDir <dir> -Actions "wait:3;shot:a" -AppArgs "--seed 1 --no-audio --spawn-x 700"
param(
    [Parameter(Mandatory = $true)][string]$OutDir,
    [string]$Actions = "wait:3;shot:screen",
    [string]$AppArgs = "--seed 1 --no-audio",
    [string]$Exe = "",
    [switch]$KeepRunning
)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class QaNative {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, int data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X; public int Y; }
    public static void LeftDown() { mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero); }
    public static void LeftUp() { mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero); }
    public static void RightDown() { mouse_event(0x0008, 0, 0, 0, UIntPtr.Zero); }
    public static void RightUp() { mouse_event(0x0010, 0, 0, 0, UIntPtr.Zero); }
    public static void Wheel(int delta) { mouse_event(0x0800, 0, 0, delta, UIntPtr.Zero); }
}
"@
[QaNative]::SetProcessDPIAware() | Out-Null

if ([string]::IsNullOrEmpty($Exe)) {
    $Exe = Join-Path $PSScriptRoot "..\target\debug\desktop-kents-app.exe"
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Get-Process desktop-kents-app -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500

$argList = @("--data-dir", $OutDir) + ($AppArgs -split " " | Where-Object { $_ -ne "" })
$p = Start-Process -FilePath $Exe -ArgumentList $argList -PassThru -RedirectStandardOutput (Join-Path $OutDir "stdout.log") -RedirectStandardError (Join-Path $OutDir "stderr.log")

function Take-Shot([string]$name) {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
    $shot = Join-Path $OutDir ($name + ".png")
    $bmp.Save($shot, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
    Write-Output "shot: $shot"
}

foreach ($action in ($Actions -split ";")) {
    $a = $action.Trim()
    if ($a -eq "") { continue }
    $parts = $a -split ":", 2
    $cmd = $parts[0]
    $arg = if ($parts.Length -gt 1) { $parts[1] } else { "" }
    switch ($cmd) {
        "wait" { Start-Sleep -Milliseconds ([int]([double]$arg * 1000)) }
        "move" {
            $xy = $arg -split ","
            [QaNative]::SetCursorPos([int]$xy[0], [int]$xy[1]) | Out-Null
        }
        "click" { [QaNative]::LeftDown(); Start-Sleep -Milliseconds 70; [QaNative]::LeftUp() }
        "down" { [QaNative]::LeftDown() }
        "up" { [QaNative]::LeftUp() }
        "rclick" { [QaNative]::RightDown(); Start-Sleep -Milliseconds 70; [QaNative]::RightUp() }
        "wheel" { [QaNative]::Wheel([int]$arg) }
        "shot" { Take-Shot $arg }
        default { Write-Output "unknown action: $a" }
    }
}
if (-not $KeepRunning) {
    Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
} else {
    Write-Output "app still running: pid=$($p.Id)"
}
