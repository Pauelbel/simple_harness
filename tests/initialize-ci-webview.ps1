# Prepare the disposable runner for the native queue test.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Requires a disposable GitHub-hosted Windows runner.'
}
$work = New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP ("queue-webview-" + [guid]::NewGuid().ToString('N')))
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

Initialize-WebView
