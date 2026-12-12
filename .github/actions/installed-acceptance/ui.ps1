param([int]$AppId,[string]$Phase,[string]$Endpoint,[string]$Folder)
$ErrorActionPreference='Stop'
if($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_ACTIONS -ne 'true'){throw 'Hosted fixture only'}
Add-Type -AssemblyName WindowsBase,UIAutomationTypes,UIAutomationClient,System.Windows.Forms
$ae=[Windows.Automation.AutomationElement]
$scope=[Windows.Automation.TreeScope]
$kind=[Windows.Automation.ControlType]
$app=Get-Process -Id $AppId
$owned=[Windows.Automation.PropertyCondition]::new($ae::ProcessIdProperty,$AppId)
function Control([string]$Name,$Type=$null){
  $deadline=[datetime]::UtcNow.AddSeconds(12)
  $cond=[Windows.Automation.PropertyCondition]::new($ae::NameProperty,$Name)
  if($Type){$cond=[Windows.Automation.AndCondition]::new($cond,[Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty,$Type))}
  do {
    foreach($window in $ae::RootElement.FindAll($scope::Children,$owned)){
      foreach($item in $window.FindAll($scope::Descendants,$cond)){
        if($item.Current.IsEnabled -and !$item.Current.IsOffscreen){return $item}
      }
    }
    Start-Sleep -Milliseconds 100
  }while([datetime]::UtcNow -lt $deadline)
  $names=foreach($w in $ae::RootElement.FindAll($scope::Children,$owned)){ $w.FindAll($scope::Descendants,[Windows.Automation.Condition]::TrueCondition) | Where-Object {!$_.Current.IsOffscreen} | ForEach-Object {$_.Current.Name} | Where-Object {$_} | Select-Object -First 65 }
  throw "Missing $Name in synthetic window: $($names -join ' | ')"
}
function Press($name,$type=$null){
  $item=Control $name $type
  $pat=$null
  if($item.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$pat)){$pat.Invoke()}
  else{$item.SetFocus();[Windows.Forms.SendKeys]::SendWait('{ENTER}')}
  Start-Sleep -Milliseconds 150
}
function Fill($name,$value){
  $item=Control $name $kind::Edit
  $item.SetFocus()
  $item.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($value)
}
function Description { (Control 'Описание' $kind::Edit).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value }
function OpenEditor {Press 'Настройки бота: Test queue';Press 'Дополнительные настройки'}
function ExpandPrompt {Press 'Редакции инструкции бота'}
$original='Исходная инструкция фикстуры'
$proposed='Проверенная редакция фикстуры'
if($Phase -eq 'setup'){
  Press 'Выбрать модель'
  Fill 'Адрес сервера' $Endpoint
  Press 'Найти модели'
  Press 'Готово'
  Press 'Боты'
  Press 'Создать бота'
  Fill 'Имя' 'Test'
  Fill 'Заголовок' 'Test queue'
  Fill 'Описание' $original
  Press 'Создать бота'
  $deadline=[datetime]::UtcNow.AddSeconds(12)
  do {
    $dialog=$ae::RootElement.FindAll($scope::Children,$owned) | Where-Object {$_.Current.ClassName -eq '#32770'} | Select-Object -First 1
    if(!$dialog){Start-Sleep -Milliseconds 100}
  }while(!$dialog -and [datetime]::UtcNow -lt $deadline)
  if(!$dialog){throw 'Folder picker unavailable'}
  $address=$dialog.FindAll($scope::Descendants,[Windows.Automation.Condition]::TrueCondition) |
    Where-Object {$_.Current.Name -like 'Address: *'} | Select-Object -First 1
  if(!$address){throw 'Folder picker location unavailable'}
  $parent=[IO.Path]::GetFullPath($address.Current.Name.Substring(9))
  $docs=[Environment]::GetFolderPath('MyDocuments')
  if($parent -ne $docs -and !$parent.StartsWith($docs+'\',[StringComparison]::OrdinalIgnoreCase)){
    throw 'Expected an isolated runner Documents location'
  }
  $name='Acceptance-'+[guid]::NewGuid().ToString('N')
  [void][IO.Directory]::CreateDirectory((Join-Path $parent $name))
  $item=Control $name $kind::ListItem
  $item.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
  Press 'Select Folder' $kind::Button
  OpenEditor
  Press 'Расписание текстовой задачи'
  Fill 'Задача' 'Ответь словом минута'
  Press 'Сохранить расписание'
  [void](Control 'Отключить расписание')
  Press 'Отмена' $kind::Button
}
if($Phase -eq 'prompt'){
  OpenEditor
  ExpandPrompt
  Press 'Предложить правку описания'
  [void](Control 'Принять в черновик')
  if((Description) -cne $original){throw 'Proposal changed description before approval'}
  Press 'Принять в черновик'
  if((Description) -cne $proposed){throw 'Proposal missing from draft'}
  Press 'Отмена' $kind::Button
  OpenEditor
  if((Description) -cne $original){throw 'Cancelled draft persisted'}
  ExpandPrompt
  Press 'Предложить правку описания'
  Press 'Принять в черновик'
  Press 'Сохранить бота'
  [void](Control 'Сообщение' $kind::Edit)
}
if($Phase -eq 'restart'){
  Press 'Боты'
  OpenEditor
  if((Description) -cne $proposed){throw 'Saved instruction missing after restart'}
  ExpandPrompt
  Press 'Версия 1'
  [void](Control $original)
  Press 'Отмена' $kind::Button
  Fill 'Сообщение' 'Проверка новой инструкции'
  Press 'Отправить'
}
