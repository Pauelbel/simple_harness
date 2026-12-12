param([int]$AppProcess,[string]$Fixture)
$ErrorActionPreference='Stop'
$fs=New-Object -ComObject Scripting.FileSystemObject
$fixtureRoot=$fs.GetFolder($Fixture)
$expectedTemp=$fs.GetFolder([IO.Path]::GetTempPath())
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $fixtureRoot.ParentFolder.ShortPath -ne $expectedTemp.ShortPath -or
    (Split-Path $Fixture -Leaf) -notlike 'registered-text-*') { throw 'Requires isolated CI fixture' }
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$root=[Windows.Automation.AutomationElement]::RootElement
$scope=[Windows.Automation.TreeScope]
$element=[Windows.Automation.AutomationElement]
$condition=[Windows.Automation.PropertyCondition]::new($element::ProcessIdProperty,$AppProcess)
$deadline=[DateTime]::UtcNow.AddSeconds(20)
while ([DateTime]::UtcNow -lt $deadline) {
    foreach ($window in $root.FindAll($scope::Children,$condition)) {
        if ($window.Current.ClassName -ne '#32770') {continue}
        $field=$window.FindFirst($scope::Descendants,[Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty,'1001'))
        $button=$window.FindFirst($scope::Descendants,[Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty,'1'))
        if (!$field -or !$button) {continue}
        $value=$field.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
        if ($value.Current.Value -notin @('bot-report','bot-report.json')) {continue}
        $value.SetValue((Join-Path $Fixture 'verified-report.json'))
        $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        return
    }
    Start-Sleep -Milliseconds 100
}
throw 'Expected report Save dialog was unavailable'
