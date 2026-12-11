param([int]$AppProcess, [guid]$Version)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Requires a disposable CI runner' }
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::RootElement
$scope = [System.Windows.Automation.TreeScope]::Descendants
$pidCondition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $AppProcess)
$deadline = [DateTime]::UtcNow.AddSeconds(20)
while ([DateTime]::UtcNow -lt $deadline) {
    $windows = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $pidCondition)
    foreach ($window in $windows) {
        if ($window.Current.Name -ne 'Подтверждение владельца') { continue }
        $children = $window.FindAll($scope, [System.Windows.Automation.Condition]::TrueCondition)
        if (-not ($children | Where-Object { $_.Current.Name -like "*$Version*" })) { continue }
        $ok = $children | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and ($_.Current.AutomationId -eq '1' -or $_.Current.Name -eq 'OK') } | Select-Object -First 1
        if ($ok) {
            $ok.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
            exit 0
        }
    }
    Start-Sleep -Milliseconds 100
}
throw 'Owner confirmation for the exact fixture version was not found'
