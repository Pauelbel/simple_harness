# Run from apps after staging the signed installer on a fresh GitHub-hosted runner.
param([Parameter(Mandatory)][string]$Installer, [string]$VerifyTag = $env:RELEASE_TAG, [switch]$ThroughSettings)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $VerifyTag -notin 'v1.1.0', 'v1.1.1', 'v1.2.0', 'v1.3.0', 'v1.3.1', 'v1.3.2', 'v1.4.0', 'v1.5.0', 'v1.5.1', 'v1.6.0', 'v1.6.1', 'v1.7.0') {
    throw 'This installation test requires the disposable GitHub-hosted Windows release runner.'
}
$candidate = (Resolve-Path -LiteralPath $Installer).Path
$prefs = Join-Path $env:APPDATA 'ai.mysimple.desktop'
$local = Join-Path $env:LOCALAPPDATA 'ai.mysimple.desktop'
if ((Test-Path -LiteralPath $prefs) -or (Test-Path -LiteralPath $local)) {
    throw 'An application profile already exists. The upgrade test requires a clean runner.'
}
$work = New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP ("msa-upgrade-" + [guid]::NewGuid().ToString('N')))
$destination = Join-Path $work.FullName 'application'
$notes = Join-Path $work.FullName 'notes'
$title = 'Upgrade verification'
$content = 'This note survived the Windows installer upgrade.'

function Get-WebViewVersion {
    $runtimeId = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    foreach ($clients in 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients', 'HKCU:\Software\Microsoft\EdgeUpdate\Clients') {
        $version = Get-ItemPropertyValue -LiteralPath "$clients\$runtimeId" -Name pv -ErrorAction SilentlyContinue
        if ($version -and [version]$version -gt [version]'0.0.0.0') { return $version }
    }
}

function Initialize-WebView {
    $version = Get-WebViewVersion
    if (-not $version) {
        $bootstrap = Join-Path $work.FullName 'MicrosoftEdgeWebview2Setup.exe'
        Invoke-WebRequest 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrap -MaximumRetryCount 3
        $signature = Get-AuthenticodeSignature -LiteralPath $bootstrap
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -ne 'Microsoft Corporation') {
            throw 'Microsoft WebView2 bootstrapper publisher could not be verified.'
        }
        $setup = Start-Process -FilePath $bootstrap -ArgumentList '/silent /install' -WindowStyle Hidden -PassThru
        if (-not $setup.WaitForExit(300000)) { $setup.Kill($true); throw 'WebView2 prerequisite installation timed out.' }
        $version = Get-WebViewVersion
        if (-not $version) { throw "WebView2 prerequisite missing after bootstrapper exit $($setup.ExitCode)." }
    }
    Write-Host "Evergreen WebView2 Runtime $version"
}

function Install-Version([string]$Setup, [string]$Expected, [switch]$Clean) {
    # The renamed updater must rediscover the existing, non-default install path without /D.
    $renamed = [version]$Expected -ge [version]'1.3.1'
    $product = if ($renamed) { 'Simple Harness' } else { 'My Simple AI' }
    $options = if (!$Clean -and $renamed -and $Expected -eq $newVersion) { '/S /UPDATE' } else { "/S /D=$destination" }
    $process = Start-Process -FilePath $Setup -ArgumentList $options -PassThru -WindowStyle Hidden
    if (-not $process.WaitForExit(120000)) { $process.Kill($true); throw "Installer timed out: $Expected" }
    if ($process.ExitCode -ne 0) { throw "Installer $Expected failed with exit code $($process.ExitCode)" }
    $apps = @(Get-ChildItem -LiteralPath $destination -File -Filter '*.exe' | Where-Object {
        $_.Name -notmatch '^uninstall' -and $_.VersionInfo.ProductName -eq $product -and
        $_.VersionInfo.ProductVersion -eq $Expected
    })
    if ($apps.Count -ne 1) { throw "Expected one installed $product $Expected under $destination." }
    if ($renamed) {
        $uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
        if ((Test-Path -LiteralPath "$uninstall\My Simple AI") -or
            (Get-ItemPropertyValue -LiteralPath "$uninstall\Simple Harness" -Name DisplayVersion) -ne $Expected) {
            throw 'The renamed app must have one current uninstall entry.'
        }
        $shell = New-Object -ComObject WScript.Shell
        foreach ($folder in 'DesktopDirectory', 'Programs') {
            $dir = [Environment]::GetFolderPath($folder)
            $shortcut = Join-Path $dir 'Simple Harness.lnk'
            if ((Test-Path -LiteralPath (Join-Path $dir 'My Simple AI.lnk')) -or
                !(Test-Path -LiteralPath $shortcut) -or $shell.CreateShortcut($shortcut).TargetPath -ne $apps[0].FullName) {
                throw "Shortcut migration failed in $folder."
            }
        }
        Write-Host 'Verified the Simple Harness product name, uninstall entry, desktop and Start menu shortcuts.'
    }
    return $apps[0].FullName
}

function Assert-Running($App) {
    $App.Refresh()
    if ($App.HasExited) { throw ('Installed application exited with code 0x{0:X8}.' -f $App.ExitCode) }
}

function Assert-AccessibleNote($App) {
    Add-Type -AssemblyName WindowsBase, UIAutomationTypes, UIAutomationClient
    $element = [System.Windows.Automation.AutomationElement]
    $scope = [System.Windows.Automation.TreeScope]
    $pidMatch = [System.Windows.Automation.PropertyCondition]::new($element::ProcessIdProperty, $App.Id)
    $titleMatch = [System.Windows.Automation.PropertyCondition]::new($element::NameProperty, $title)
    $bodyMatch = [System.Windows.Automation.PropertyCondition]::new($element::NameProperty, $content)
    $textMatch = [System.Windows.Automation.PropertyCondition]::new($element::IsTextPatternAvailableProperty, $true)
    $deadline = [DateTime]::UtcNow.AddSeconds(50)
    $sawTitle = $false
    do {
        Assert-Running $App
        $windows = $element::RootElement.FindAll($scope::Children, $pidMatch)
        foreach ($window in $windows) {
            try {
                if (-not $window.FindFirst($scope::Descendants, $titleMatch)) { continue }
                $sawTitle = $true
                if ($window.FindFirst($scope::Descendants, $bodyMatch)) { return }
                foreach ($doc in $window.FindAll($scope::Descendants, $textMatch)) {
                    $text = $doc.GetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern)
                    if ($text.DocumentRange.GetText(16384).Contains($content)) { return }
                }
            } catch [System.Windows.Automation.ElementNotAvailableException] { }
        }
        Start-Sleep -Milliseconds 300
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "UI Automation could not read the open note. Application alive, windows=$($windows.Count), saw title=$sawTitle."
}

function Assert-NoteOpens([string]$Exe, [string]$Expected) {
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()
    $start = [Diagnostics.ProcessStartInfo]::new($Exe)
    $start.UseShellExecute = $false
    $start.WindowStyle = 'Hidden'
    $start.WorkingDirectory = Split-Path -LiteralPath $Exe
    $start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--force-renderer-accessibility --remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"
    $start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $work.FullName 'webview-profile'
    $app = [Diagnostics.Process]::Start($start)
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        $cdp = $false
        do {
            Assert-Running $app
            try { $cdp = [bool](Invoke-RestMethod "http://127.0.0.1:$port/json/version" -TimeoutSec 1).webSocketDebuggerUrl }
            catch { }
            if (-not $cdp) { Start-Sleep -Milliseconds 200 }
        } until ($cdp -or [DateTime]::UtcNow -gt $deadline)
        if (-not $cdp) {
            Add-Type -AssemblyName WindowsBase, UIAutomationTypes, UIAutomationClient
            if ([version]$Expected -ge [version]'1.1.1') {
                $builtInChat = [version]$Expected -ge [version]'1.4.0'
                $required = switch ($Expected) {
                    '1.1.1' { 'Модели', 'Чат и навыки', 'Память', 'Автотесты' }
                    '1.2.0' { 'Чат и навыки', 'Автотесты' }
                    '1.7.0' { 'Сеансы', 'Боты', 'Заметки', 'Навыки', 'Память', 'Настройки'; break }
                    { $builtInChat } { 'Чат', 'Заметки', 'Навыки', 'Память', 'Настройки' }
                    default { 'Чат' }
                }
                $root = [System.Windows.Automation.AutomationElement]::RootElement
                $scope = [System.Windows.Automation.TreeScope]
                $pidMatch = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $app.Id)
                $type = [System.Windows.Automation.AutomationElement]::ControlTypeProperty
                $buttons = [System.Windows.Automation.PropertyCondition]::new($type, [System.Windows.Automation.ControlType]::Button)
                $deadline = [DateTime]::UtcNow.AddSeconds(15)
                do {
                    $controls = @(foreach ($window in $root.FindAll($scope::Children, $pidMatch)) {
                        $window.FindAll($scope::Descendants, $buttons)
                    })
                    $names = @($controls | ForEach-Object { $_.Current.Name })
                    $missing = @($required | Where-Object { $_ -notin $names })
                    if ($missing.Count -eq 0) { break }
                    Start-Sleep -Milliseconds 250
                } while ([DateTime]::UtcNow -lt $deadline)
                if (!$builtInChat -and $Expected -ne '1.1.1' -and ('Модели' -in $names -or 'Память' -in $names)) { throw 'Settings-only plugins must stay in Settings.' }
                if ([version]$Expected -ge [version]'1.3.0' -and ('Автотесты' -in $names -or 'Чат и навыки' -in $names)) { throw 'Obsolete workspaces survived the upgrade.' }
                if ($missing.Count) { throw "Missing buttons in the upgraded app: $missing" }
                if ($builtInChat) {
                    $notebook = $controls | Where-Object { $_.Current.Name -eq 'Заметки' } | Select-Object -First 1
                    $notebook.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                }
            }
            Assert-AccessibleNote $app
            Write-Host "Installed $Expected displayed the note title and Markdown body through UI Automation."
            return
        }
        @'
const { chromium } = require('playwright-core')
const [port, title, content, version, target] = process.argv.slice(2)
;(async () => {
  const endpoint = 'http://127.0.0.1:' + port
  const browser = await chromium.connectOverCDP(endpoint, {timeout: 5000})
  try {
    const context = browser.contexts()[0]
    const page = context.pages()[0] ?? await context.waitForEvent('page', {timeout: 15000})
    page.setDefaultTimeout(20000)
    await page.waitForURL(url => url.origin === 'http://tauri.localhost')
    const rail = page.getByRole('navigation', {name: 'Разделы приложения'})
    const nav = page.getByRole('navigation', {name: 'Разделы настроек'})
    const builtInChat = ['1.4.0', '1.5.0', '1.5.1', '1.6.0', '1.6.1', '1.7.0'].includes(version)
    if (builtInChat) {
      await page.getByRole('textbox', {name: 'Сообщение', exact: true}).waitFor()
      if (['1.5.0', '1.5.1', '1.6.0', '1.6.1', '1.7.0'].includes(version)) {
        const temperature = page.getByRole('combobox', {name: 'Температура', exact: true})
        await temperature.waitFor()
        if (await temperature.locator('option:checked').textContent() !== 'Отключить') {
          throw Error('An upgraded chat must keep the model default temperature.')
        }
        await temperature.selectOption({label: 'Средний'})
        await temperature.selectOption({label: 'Отключить'})
      }
      for (const name of (version === '1.7.0' ? ['Навыки', 'Память'] : ['Чат', 'Навыки', 'Память'])) {
        await rail.getByRole('button', {name, exact: true}).waitFor()
      }
      if (['1.5.1', '1.6.0', '1.6.1', '1.7.0'].includes(target)) {
        await rail.getByRole('button', {name: 'Память', exact: true}).click()
        for (const fact of ['Preferred language is Russian', 'Editor is Zed']) {
          await page.locator('.collection').getByText(fact, {exact: true}).waitFor()
        }
      }
      await rail.getByRole('button', {name: 'Заметки', exact: true}).click()
    }
    await page.locator('button.note-card').getByText(title, {exact: true}).click()
    await page.getByRole('heading', {name: title, exact: true, level: 2}).waitFor()
    await page.locator('[contenteditable="true"]').filter({hasText: content}).first().waitFor()
    if (builtInChat) {
      await rail.getByRole('button', {name: 'Настройки', exact: true}).click()
      await nav.getByRole('button', {name: 'Модели', exact: true}).click()
      await page.getByRole('button', {name: 'OpenAI-совместимый', exact: true}).click()
      await page.getByLabel('Ключ API', {exact: true}).waitFor()
      if (await nav.getByRole('button', {name: 'Плагины', exact: true}).count()) {
        throw Error('Legacy plugin manager survived the upgrade.')
      }
    } else if (version !== '1.0.0') {
      await page.getByRole('button', {name: 'Настройки', exact: true}).click()
      await nav.getByRole('button', {name: 'Плагины', exact: true}).click()
      const compact = ['1.3.0', '1.3.1', '1.3.2'].includes(version)
      const plugins = compact ? ['Модели', 'Чат', 'Память'] : ['Модели', 'Чат и навыки', 'Память', 'Автотесты']
      for (const name of plugins) {
        const row = page.locator('.plugin-row').filter({has: page.getByText(name, {exact:true})})
        if (version === '1.1.1' || (version === '1.2.0' && ['Чат и навыки', 'Автотесты'].includes(name)) || name === 'Чат') {
          await rail.getByRole('button', {name, exact:true}).waitFor({timeout:45000})
        } else if (target === '1.1.0') {
          await row.getByRole('button', {name:'Подключить', exact:true}).click({timeout:45000})
        }
        await nav.getByRole('button', {name, exact:true}).waitFor({timeout:45000})
      }
      if (compact) {
        const obsolete = {name: /^(Автотесты|Чат и навыки)$/}
        if (await rail.getByRole('button', obsolete).count() || await nav.getByRole('button', obsolete).count()) {
          throw Error('Obsolete plugins survived the upgrade.')
        }
      }
      console.log('Verified installed plugins:', plugins.join(', '))
    }
  } finally { await browser.close() }
})().catch(error => { console.error(error); process.exitCode = 1 })
'@ | node - $port $title $content $Expected $newVersion
        if ($LASTEXITCODE -ne 0) { throw "The installed application did not open the saved note: $Exe" }
    } finally {
        if (-not $app.HasExited) {
            [void]$app.CloseMainWindow()
            if (-not $app.WaitForExit(5000)) { $app.Kill($true); $app.WaitForExit() }
        }
    }
}

$newVersion = $VerifyTag.Substring(1)
$oldVersion = @{ '1.7.0' = '1.6.1'; '1.6.1' = '1.6.0'; '1.6.0' = '1.5.1'; '1.5.1' = '1.5.0'; '1.5.0' = '1.4.0'; '1.4.0' = '1.3.2'; '1.3.2' = '1.3.1'; '1.3.1' = '1.3.0'; '1.3.0' = '1.2.0'; '1.2.0' = '1.1.1'; '1.1.1' = '1.1.0'; '1.1.0' = '1.0.0' }[$newVersion]
$baselineHashes = @{
    '1.6.1' = '64a6975cb62b1dd5ad8fc9e6ae6bd639d167d0101b00de6e03402aa4769ff6f7'
    '1.6.0' = 'd9ab88efa8c6fc74fb079f555200cca9b8d036f15488d0e170f0e37115740f76'
    '1.5.1' = '9280e978ec198c6b150d3bb63c06066c30e0b8e95c08e815c170cc54bbd2843e'
    '1.5.0' = '5553bd448d7a8dab564e22379ad263c7d07076919a80b11bf4e05247893a7b14'
    '1.4.0' = '7a43ad6e7567c99e771d25ab2aa76e1e857fae7fe9a8e4bf4b4f8ebd83b6a00b'
    '1.3.2' = '2fbe89b9731a2169d437fd8d2335a7e700d19872b3fbc9122ec623056ff5e8c8'
    '1.3.1' = 'a16a2bd4738886e4518c28a1cc9bad21dbe1ba62eb2421d4c0b9f78a7e5e8622'
    '1.3.0' = '8ada241e490e4369b8415e2be105176c7aaeadecb1c3a07d61a81ee5482b3e7c'
    '1.2.0' = '09dbcb43e97a00c8bf9e6dfc5890369b319a11d5c3e93edf4a8add918afae910'
    '1.1.1' = '8c802cba193e0374f9ed9016328cb75f829e8c47a0096a7b4d5cb24b00736a5f'
    '1.1.0' = 'a3d8196d9a869ab6ca675d8fdad57164ce43df23c2f4bc81f14c896659764a5a'
    '1.0.0' = 'b2f44e8e95d36c9e0cb97f0cbaf8e8ab421865670e13a34f3a79868b2a9cd46b'
}
$previous = Join-Path $work.FullName "$oldVersion-setup.exe"
Initialize-WebView
$prefix = if ([version]$oldVersion -ge [version]'1.3.1') { 'Simple-Harness' } else { 'My-Simple-AI' }
$asset = "https://github.com/Pauelbel/simple_harness/releases/download/v$oldVersion/${prefix}_windows-x86_64-setup.exe"
Invoke-WebRequest -Uri $asset -OutFile $previous -MaximumRetryCount 3
if ((Get-FileHash -LiteralPath $previous -Algorithm SHA256).Hash -ne $baselineHashes[$oldVersion]) {
    throw "The downloaded $oldVersion installer differs from the published baseline."
}
$chatFailures = [System.Collections.Generic.List[string]]::new()
function Test-InstalledChat([string]$Phase, [string]$Exe) {
    & node "$PSScriptRoot/installer-dialogues.mjs" $Phase $Exe $work.FullName
    if ($LASTEXITCODE -ne 0) {
        $chatFailures.Add($Phase)
        Write-Warning "Installed chat verification failed during $Phase."
        if ($Phase -eq 'update') { throw 'Cannot inspect a replacement until the updater succeeds.' }
    }
}
if ($newVersion -eq '1.7.0') {
    $cleanExe = Install-Version $candidate $newVersion -Clean
    Test-InstalledChat clean $cleanExe
    # Reopen the same clean installation and its dedicated WebView profile.
    Test-InstalledChat clean $cleanExe
    $uninstaller = Join-Path $destination 'uninstall.exe'
    $remove = Start-Process -FilePath $uninstaller -ArgumentList "/S _?=$destination" -WindowStyle Hidden -PassThru
    if (!$remove.WaitForExit(120000) -or $remove.ExitCode -ne 0 -or (Test-Path -LiteralPath $cleanExe)) {
        throw 'Clean installation was not removed from the disposable runner.'
    }
}
$oldExe = Install-Version $previous $oldVersion
New-Item -ItemType Directory -Path $prefs, $notes -Force | Out-Null
$note = Join-Path $notes 'upgrade.md'
$settings = Join-Path $prefs 'notes-root.json'
[IO.File]::WriteAllText($note, "# $title`n`n$content`n")
[IO.File]::WriteAllText($settings, (ConvertTo-Json -InputObject $notes -Compress))
if ($oldVersion -in '1.1.0', '1.1.1', '1.2.0', '1.3.0', '1.3.1', '1.3.2') {
    # Recreate receipts using the signed catalog that matches the previous release assets.
    $receiptDir = New-Item -ItemType Directory -Path (Join-Path $local 'plugins/packages-v3') -Force
    $fixture = switch ($oldVersion) {
        { $_ -in '1.3.0', '1.3.1', '1.3.2' } { '../plugins/catalog-desktop.signed.json' }
        '1.2.0' { '../tests/catalog-workspaces.signed.json' }
        default { '../tests/catalog-v3.signed.json' }
    }
    $catalog = [Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path $fixture)))
    $ids = @('models', 'chat', 'memory')
    if ($oldVersion -notin '1.3.0', '1.3.1', '1.3.2') { $ids += 'autotests' }
    foreach ($id in $ids) {
        $oldPackage = Join-Path $work.FullName "$id.json"
        Invoke-WebRequest -Uri "https://github.com/Pauelbel/simple_harness/releases/download/v$oldVersion/msa-$id.json" -OutFile $oldPackage -MaximumRetryCount 3
        $package = [Convert]::ToBase64String([IO.File]::ReadAllBytes($oldPackage))
        $receipt = @{ enabled = $true; catalog = $catalog; package = $package } | ConvertTo-Json -Compress
        [IO.File]::WriteAllText((Join-Path $receiptDir.FullName "$id.json"), $receipt)
    }
}
if ($newVersion -in '1.5.1', '1.6.0', '1.6.1', '1.7.0') {
    $memoryDir = New-Item -ItemType Directory -Path (Join-Path $local 'memories') -Force
    $fixtures = @{ 'USER.md' = 'Preferred language is Russian'; 'MEMORY.md' = 'Editor is Zed' }
    foreach ($file in $fixtures.Keys) {
        [IO.File]::WriteAllText((Join-Path $memoryDir.FullName $file), $fixtures[$file])
    }
}
if ($newVersion -eq '1.7.0') {
    Test-InstalledChat seed $oldExe
    Test-InstalledChat before $oldExe
}
Assert-NoteOpens $oldExe $oldVersion
$before = (Get-FileHash -LiteralPath $note).Hash
if ([version]$newVersion -ge [version]'1.3.2') {
    . "$PSScriptRoot\installer-icons.ps1"
    $pins = Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar'
    $icons = New-IconFixture $oldExe $pins 'HKCU:\Control Panel\NotifyIconSettings'
}
if ($ThroughSettings) {
    Test-InstalledChat update $oldExe
    $newExe = $oldExe
    if ((Get-Item -LiteralPath $newExe).VersionInfo.ProductVersion -ne $newVersion) { throw 'Installed updater version mismatch.' }
} else {
    $newExe = Install-Version $candidate $newVersion
}
if ([version]$newVersion -ge [version]'1.4.0') {
    $python = Join-Path (Split-Path -LiteralPath $newExe) 'agent-runtime/python.exe'
    $result = @('{"session":"upgrade","messages":[{"role":"user","content":"test"}]}', '{"content":"ok"}') |
        & $python -I -S -B -m core
    if ($LASTEXITCODE -ne 0 -or !($result | Where-Object { ($_ | ConvertFrom-Json).type -eq 'result' })) {
        throw 'The installed agent runtime could not complete a local test turn.'
    }
}
if ([version]$newVersion -ge [version]'1.3.2') {
    $desktop = [Environment]::GetFolderPath('DesktopDirectory')
    $programs = [Environment]::GetFolderPath('Programs')
    $uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Simple Harness'
    Assert-InstalledIcons $newExe $desktop $programs $uninstall $icons (Resolve-Path 'src-tauri/icons/icon.ico').Path
}
if ($newExe -ne $oldExe -or (Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json) -ne $notes -or
    (Get-FileHash -LiteralPath $note).Hash -ne $before) { throw 'Upgrade changed the install path, note directory or saved Markdown.' }
if ($newVersion -eq '1.7.0') {
    Test-InstalledChat upgrade $newExe
    Test-InstalledChat relaunch $newExe
}
Assert-NoteOpens $newExe $newVersion
if ($newVersion -in '1.5.1', '1.6.0', '1.6.1', '1.7.0') {
    foreach ($file in $fixtures.Keys) {
        if ([IO.File]::ReadAllText((Join-Path $memoryDir.FullName $file)) -cne $fixtures[$file]) {
            throw "Upgrade changed $file."
        }
    }
    Write-Host 'Both memory documents survived the upgrade.'
}
Write-Host "Both installed releases opened the same note. Version $newVersion preserved its Markdown and storage setting."

if ($chatFailures.Count) { throw "Installed chat checks failed: $($chatFailures -join ', ')." }
