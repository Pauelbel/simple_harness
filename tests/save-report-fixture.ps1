param([int]$AppProcess,[string]$Fixture,[switch]$BotExport)
$ErrorActionPreference='Stop'
$fs=New-Object -ComObject Scripting.FileSystemObject
$fixtureRoot=$fs.GetFolder($Fixture)
$expectedTemp=$fs.GetFolder([IO.Path]::GetTempPath())
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $fixtureRoot.ParentFolder.ShortPath -ne $expectedTemp.ShortPath -or
    (Split-Path $Fixture -Leaf) -notlike 'registered-text-*') { throw 'Requires isolated CI fixture' }
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class ReportSaveDialog {
    delegate bool Callback(IntPtr window, IntPtr unused);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr unused);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Callback callback, IntPtr unused);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int max);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr window, uint msg, IntPtr value, StringBuilder buffer);
    [DllImport("user32.dll", EntryPoint="SendMessageW")] static extern IntPtr EditMessage(IntPtr window, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint msg, IntPtr a, IntPtr b);
    static string ClassName(IntPtr window) {
        var result=new StringBuilder(128); GetClassName(window,result,result.Capacity); return result.ToString();
    }
    public static bool Save(int process, string path, string expected) {
        bool clicked=false;
        EnumWindows(delegate(IntPtr dialog,IntPtr unused){
            uint pid; GetWindowThreadProcessId(dialog,out pid);
            if(pid!=process || !IsWindowVisible(dialog) || ClassName(dialog)!="#32770") return true;
            var ok=GetDlgItem(dialog,1);
            if(ok==IntPtr.Zero || !IsWindowEnabled(ok)) return true;
            EnumChildWindows(dialog,delegate(IntPtr child,IntPtr param){
                if(ClassName(child)!="Edit" || !IsWindowVisible(child)) return true;
                var text=new StringBuilder(512);
                SendMessage(child,0x000D,(IntPtr)text.Capacity,text);
                if(text.ToString()!=expected+".json" && text.ToString()!=expected) return true;
                // Editing through the textbox sends the shell its change notifications.
                EditMessage(child,0x00B1,IntPtr.Zero,new IntPtr(-1)); // EM_SETSEL
                foreach(char ch in path) EditMessage(child,0x0102,(IntPtr)(int)ch,IntPtr.Zero); // WM_CHAR
                text.Clear();
                SendMessage(child,0x000D,(IntPtr)text.Capacity,text);
                if(!String.Equals(text.ToString(),path,StringComparison.OrdinalIgnoreCase)) return true;
                clicked=PostMessage(ok,0x00F5,IntPtr.Zero,IntPtr.Zero);
                return !clicked;
            },IntPtr.Zero);
            return !clicked;
        },IntPtr.Zero);
        return clicked;
    }
}
'@
$expected=if ($BotExport) {'bot-export'} else {'bot-report'}
$filename=if ($BotExport) {'verified-bot.json'} else {'verified-report.json'}
$deadline=[DateTime]::UtcNow.AddSeconds(20)
while ([DateTime]::UtcNow -lt $deadline) {
    if ([ReportSaveDialog]::Save($AppProcess,(Join-Path $Fixture $filename),$expected)) {return}
    Start-Sleep -Milliseconds 100
}
throw 'Expected report Save dialog was unavailable'
