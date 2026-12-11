param([int]$AppProcess, [string]$Destination)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class QueueWindow {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
}
'@
$window = (Get-Process -Id $AppProcess).MainWindowHandle
$rect = New-Object QueueWindow+Rect
if (!$window -or ![QueueWindow]::GetWindowRect($window, [ref]$rect)) { throw 'Missing fixture window' }
$image = New-Object Drawing.Bitmap ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
$graphics = [Drawing.Graphics]::FromImage($image)
$dc = $graphics.GetHdc()
try {
    if (![QueueWindow]::PrintWindow($window, $dc, 2)) { throw 'Could not capture fixture window' }
} finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
try { $image.Save($Destination, [Drawing.Imaging.ImageFormat]::Png) } finally { $image.Dispose() }
