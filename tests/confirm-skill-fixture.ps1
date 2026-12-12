param([int]$AppProcess, [guid]$Version, [guid]$Current = [guid]::Empty, [switch]$Decline, [switch]$CopyDraft, [switch]$BrowserReport)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Requires a disposable GitHub-hosted Windows runner'
}
Add-Type @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
public static class SkillDialogFixture {
    delegate bool WindowCallback(IntPtr window, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint thread, WindowCallback callback, IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder name, int max);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder name, int max);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll", SetLastError=true)] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

    static readonly System.Collections.Generic.HashSet<string> seen = new System.Collections.Generic.HashSet<string>();
    public static bool ClickExact(Process app, string expected, int button) {
        foreach (ProcessThread thread in app.Threads) {
            bool clicked = false;
            EnumThreadWindows((uint)thread.Id, delegate(IntPtr hwnd, IntPtr unused) {
                uint owner;
                GetWindowThreadProcessId(hwnd, out owner);
                if (owner != app.Id || !IsWindowVisible(hwnd) || !IsWindowEnabled(hwnd)) return true;
                var text = new StringBuilder(512);
                GetClassName(hwnd,text,text.Capacity);
                if (text.ToString() != "#32770") return true;
                GetWindowText(hwnd,text,text.Capacity);
                if (seen.Add(text.ToString())) Console.WriteLine("Observed fixture dialog: " + text);
                if (text.ToString() != expected) return true;
                // TDM_CLICK_BUTTON activates the actual IDOK or IDCANCEL button.
                clicked = PostMessage(hwnd, 0x0400 + 102, new IntPtr(button), IntPtr.Zero);
                if (clicked) Console.WriteLine("Native TaskDialog button " + button + ": " + text);
                return !clicked;
            }, IntPtr.Zero);
            if (clicked) return true;
        }
        return false;
    }
}
'@
$expected = "Подтверждение владельца — $Version"
if ($Current -ne [guid]::Empty) { $expected = "Выбор версии — $Current → $Version" }
if ($CopyDraft) { $expected = "Сохранить в черновик — $Version" }
if ($BrowserReport) { $expected = "Доступ к отчёту очереди" }
$button = if ($Decline) { 2 } else { 1 }
$deadline = [DateTime]::UtcNow.AddSeconds(20)
while ([DateTime]::UtcNow -lt $deadline) {
    $app = Get-Process -Id $AppProcess
    if ([SkillDialogFixture]::ClickExact($app, $expected, $button)) { exit 0 }
    Start-Sleep -Milliseconds 100
}
throw "No native fixture dialog matched $expected (pid $AppProcess)"
