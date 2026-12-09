# Interact with the installed executable on a disposable Windows desktop.
param(
    [Parameter(Mandatory)][ValidateSet('clean','seed','before','upgrade','relaunch','update')][string]$Phase,
    [Parameter(Mandatory)][int]$AppId,
    [Parameter(Mandatory)][string]$Endpoint
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName WindowsBase, UIAutomationTypes, UIAutomationClient, System.Windows.Forms
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class DesktopInput {
    private delegate bool Enumerate(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Enumerate callback, IntPtr data);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, System.Text.StringBuilder name, int size);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wp, IntPtr lp);
    public static bool OpenNotificationMenu(uint processId) {
        // Deliver the same right-button event as Explorer to tray-icon's registered owner.
        IntPtr owner = IntPtr.Zero;
        EnumWindows((hwnd, _) => {
            uint pid; GetWindowThreadProcessId(hwnd,out pid);
            var name = new System.Text.StringBuilder(100);
            if (pid == processId && GetClassName(hwnd,name,100)>0 && name.ToString()=="tray_icon_app") {
                owner=hwnd; return false;
            }
            return true;
        },IntPtr.Zero);
        return owner != IntPtr.Zero && PostMessage(owner,6002,IntPtr.Zero,(IntPtr)0x0205);
    }
    [StructLayout(LayoutKind.Sequential)] private struct Rect { public int left,top,right,bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct Point { public int x,y; }
    [DllImport("user32.dll")] private static extern IntPtr SendMessage(IntPtr hwnd,uint message,IntPtr wp,IntPtr lp);
    [DllImport("user32.dll")] private static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetMenuString(IntPtr menu,uint position,System.Text.StringBuilder text,int size,uint flags);
    [DllImport("user32.dll")] private static extern bool GetMenuItemRect(IntPtr owner,IntPtr menu,uint position,out Rect rect);
    [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(Point point);
    public static bool ClickMenuItem(uint processId,string label) {
        bool clicked=false;
        EnumWindows((hwnd,_)=>{
            uint pid; GetWindowThreadProcessId(hwnd,out pid);
            var name=new System.Text.StringBuilder(100);
            if(pid!=processId || GetClassName(hwnd,name,100)==0 || name.ToString()!="#32768") return true;
            IntPtr menu=SendMessage(hwnd,0x01E1,IntPtr.Zero,IntPtr.Zero); // MN_GETHMENU
            for(uint i=0; i<GetMenuItemCount(menu); i++) {
                var text=new System.Text.StringBuilder(256);
                GetMenuString(menu,i,text,text.Capacity,0x400); // MF_BYPOSITION
                if(text.ToString().Replace("&","")!=label) continue;
                Rect rect;
                if(!GetMenuItemRect(IntPtr.Zero,menu,i,out rect)) continue;
                Point point=new Point{x=(rect.left+rect.right)/2,y=(rect.top+rect.bottom)/2};
                if (WindowFromPoint(point)!=hwnd || !SetCursorPos(point.x,point.y) || WindowFromPoint(point)!=hwnd) continue;
                mouse_event(2,0,0,0,UIntPtr.Zero);
                mouse_event(4,0,0,0,UIntPtr.Zero);
                clicked=true;
                return false;
            }
            return true;
        },IntPtr.Zero);
        return clicked;
    }
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
}
"@
$app = Get-Process -Id $AppId
$appPath = $app.Path
$element = [System.Windows.Automation.AutomationElement]
$scope = [System.Windows.Automation.TreeScope]
$type = [System.Windows.Automation.ControlType]
$root = $element::RootElement
$owned = [System.Windows.Automation.PropertyCondition]::new($element::ProcessIdProperty, $AppId)
function Find-Control($Parent, [string]$Name, $Kind) {
    $nameMatch = [System.Windows.Automation.PropertyCondition]::new($element::NameProperty, $Name)
    $condition = if ($Kind) {
        [System.Windows.Automation.AndCondition]::new($nameMatch, [System.Windows.Automation.PropertyCondition]::new($element::ControlTypeProperty, $Kind))
    } else { $nameMatch }
    foreach ($item in $Parent.FindAll($scope::Descendants, $condition)) {
        if ($item.Current.IsEnabled -and !$item.Current.IsOffscreen) { return $item }
    }
}
function Control([string]$Name, $Kind, [int]$Seconds=14) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    do {
        $app.Refresh()
        if ($app.HasExited) { throw "Application exited while waiting for $Name." }
        foreach ($window in $root.FindAll($scope::Children, $owned)) {
            try {
                $item = Find-Control $window $Name $Kind
                if ($item) { return $item }
            } catch [System.Windows.Automation.ElementNotAvailableException] { }
        }
        Start-Sleep -Milliseconds 110
    } while ([DateTime]::UtcNow -lt $deadline)
    $names = @(foreach ($window in $root.FindAll($scope::Children, $owned)) {
        $window.FindAll($scope::Descendants,[System.Windows.Automation.Condition]::TrueCondition) |
            Where-Object { !$_.Current.IsOffscreen } | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -First 65
    })
    throw "During $Phase, missing accessible control [$Name]. Visible in the test process: $($names -join ' | ')"
}
function Press($Item) {
    $invoke = $null
    if ($Item.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$invoke)) {
        $invoke.Invoke()
    } else {
        $Item.SetFocus()
        [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    }
}
function Click([string]$Name) { Press (Control $Name $type::Button) }
function Fill([string]$Name, [string]$Value) {
    $field = Control $Name $type::Edit
    $field.SetFocus()
    $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Value)
}
function Assert-Draft([string]$Expected) {
    $field = Control 'Сообщение' $type::Edit
    $actual = $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
    if ($actual -cne $Expected) { throw "Draft mismatch in $Phase. Expected [$Expected], observed [$actual]." }
}
function Shell-Icon {
    foreach ($window in $root.FindAll($scope::Children, [System.Windows.Automation.Condition]::TrueCondition)) {
        if ($window.Current.ClassName -in 'Shell_TrayWnd','NotifyIconOverflowWindow','TopLevelWindowForOverflowXamlIsland') {
            $icon = Find-Control $window 'Simple Harness' $type::Button
            if ($icon) { return $icon }
        }
    }
}
function Click-TrayExit {
    for ($i=0; $i -lt 25; $i++) {
        if ([DesktopInput]::ClickMenuItem($app.Id,'Выйти')) { return $true }
        Start-Sleep -Milliseconds 100
    }
    return $false
}
function Quit-FromTray {
    $app.Refresh()
    if (!$app.CloseMainWindow()) { throw 'Could not close the installed application window.' }
    Start-Sleep -Milliseconds 500
    $app.Refresh()
    if ($app.HasExited) { throw 'Closing the window unexpectedly quit the application.' }
    $icon = Shell-Icon
    if (!$icon) {
        $taskbar = $root.FindFirst($scope::Children, [System.Windows.Automation.PropertyCondition]::new($element::ClassNameProperty,'Shell_TrayWnd'))
        if ($taskbar) {
            $overflow = $taskbar.FindAll($scope::Descendants,[System.Windows.Automation.Condition]::TrueCondition) |
                Where-Object { !$_.Current.IsOffscreen -and ($_.Current.AutomationId -in 'SystemTrayIcon','Chevron' -or $_.Current.Name -match 'Show hidden icons|Show Hidden Icons|Показать скрытые значки') -and $_.Current.Name -match 'hidden|скрыт' } |
                Select-Object -First 1
            if ($overflow) { Press $overflow }
        }
        for ($i=0; $i -lt 25 -and !$icon; $i++) { Start-Sleep -Milliseconds 120; $icon=Shell-Icon }
    }
    $clicked = $false
    if ($icon) {
        try {
            $point=$icon.GetClickablePoint()
            [void][DesktopInput]::SetCursorPos([int]$point.X,[int]$point.Y)
            [DesktopInput]::mouse_event(8,0,0,0,[UIntPtr]::Zero)
            [DesktopInput]::mouse_event(16,0,0,0,[UIntPtr]::Zero)
            $clicked = Click-TrayExit
        } catch { Write-Host 'Shell did not expose a clickable notification icon.' }
    }
    if (!$clicked) {
        if (![DesktopInput]::OpenNotificationMenu($app.Id)) { throw 'The installed app has no notification window.' }
        if (!(Click-TrayExit)) { throw 'Could not click the Exit command in the installed notification menu.' }
        Write-Host 'Opened the installed notification menu through the shell callback.'
    }
    if (!$app.WaitForExit(15000)) { throw 'Full exit from the tray did not succeed.' }
}
$question = 'История проверки обновления'
$reply = 'Ответ до обновления'
$ordinary = 'Неотправленный текст сеанса'
$botDraft = 'Неотправленный текст бота'
[void](Control 'Сообщение' $type::Edit 45)
[void][DesktopInput]::SetForegroundWindow($app.MainWindowHandle)
if ($Phase -eq 'clean') {
    [void](Control 'Новый сеанс' $type::Button)
    Assert-Draft ''
    Click 'Боты'
    [void](Control 'Ботов пока нет.' $null)
    Click 'Заметки'
    [void](Control 'Новая заметка' $type::Button)
} else {
    if ($Phase -eq 'seed') {
        Click 'Выбрать модель'
        Fill 'Адрес сервера' $Endpoint
        Click 'Найти модели'
        [void](Control 'Готово' $type::Button)
        Click 'Готово'
        [void](Control 'upgrade-fixture' $type::Button)
        Fill 'Сообщение' $question
        Click 'Отправить'
        [void](Control $reply $type::Text)
        Fill 'Сообщение' $ordinary
    }
    if ($Phase -in 'upgrade','relaunch') {
        Click 'Сеансы'
        Click $question
    }
    [void](Control $question $type::Text)
    [void](Control $reply $type::Text)
    Assert-Draft $ordinary
    if ($Phase -in 'upgrade','relaunch') {
        Click 'Боты'
        if ($Phase -eq 'upgrade') {
            Click 'Создать бота'
            Fill 'Имя' 'qa'
            Fill 'Заголовок' 'Проверка миграции'
            Fill 'Описание' 'Изолированный тест'
            Click 'Создать бота'
            Assert-Draft ''
            Fill 'Сообщение' $botDraft
        } else { Click 'Проверка миграции' }
        Assert-Draft $botDraft
        [void](Control "Вкладка: $botDraft" $type::Button)
        Click "Вкладка: $question"
        Assert-Draft $ordinary
        [void](Control $reply $type::Text)
    }
    if ($Phase -eq 'update') {
        Click 'Настройки'
        Click 'Обновить до 1.7.0'
        Press (Control 'Перезапустить для обновления' $type::Button 120)
        if (!$app.WaitForExit(120000)) { throw 'The previous version did not exit while applying the signed update.' }
        $deadline = [DateTime]::UtcNow.AddSeconds(100)
        do {
            $replacement = Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($appPath)) -ErrorAction Ignore |
                Where-Object { $_.Id -ne $AppId -and $_.Path -eq $appPath } | Select-Object -First 1
            if (!$replacement) { Start-Sleep -Milliseconds 300 }
        } while (!$replacement -and [DateTime]::UtcNow -lt $deadline)
        if (!$replacement -or (Get-Item -LiteralPath $appPath).VersionInfo.ProductVersion -ne '1.7.0') {
            throw 'The updater did not relaunch the installed 1.7.0 executable.'
        }
        $app = $replacement
        $owned = [System.Windows.Automation.PropertyCondition]::new($element::ProcessIdProperty, $app.Id)
        [void](Control 'Новый сеанс' $type::Button 45)
        Assert-Draft $ordinary
        [void](Control $reply $type::Text)
    }
}
Write-Host "Content and draft checks passed during $Phase."
Quit-FromTray
Write-Host "Installed application passed $Phase through Windows UI Automation."
