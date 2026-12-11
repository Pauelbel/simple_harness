# Only for a disposable Windows VM. No saved credential or account policy change.
$ErrorActionPreference = 'Stop'
$name = 'p21' + [guid]::NewGuid().ToString('N').Substring(0,12)
$password = ConvertTo-SecureString ([guid]::NewGuid().ToString('N') + 'aA1!') -AsPlainText -Force
$python = (Get-Command python.exe).Source
$root = Join-Path $env:PUBLIC $name
$user = New-LocalUser -Name $name -Password $password
try {
    $sid = $user.SID.Value
    $users = Get-LocalGroup -SID 'S-1-5-32-545'
    if ($sid -notin (Get-LocalGroupMember $users).SID.Value) {
        Add-LocalGroupMember -Group $users -Member $user
    }
    New-Item -Type Directory -Path $root | Out-Null
    $data = New-Item -Type Directory -Path "$root/data"
    foreach ($dir in 'other','rw') {
        New-Item -Type Directory -Path "$data/$dir" | Out-Null
    }
    New-Item -Type SymbolicLink -Path "$data/rw/prepared-symlink" -Target "$data/other" | Out-Null
    New-Item -Type Junction -Path "$data/rw/prepared-junction" -Target "$data/other" | Out-Null
    Write-Output 'Runner prepared directory symlink and junction'
    icacls.exe $data.FullName /grant "*${sid}:(OI)(CI)M"
    if ($LASTEXITCODE) { throw 'Fixture directory ACL setup failed' }
    $check = Join-Path $PSScriptRoot 'check.py'
    $credential = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
    $proc = Start-Process $python -Credential $credential -LoadUserProfile -WorkingDirectory $root -PassThru -Wait `
        -ArgumentList "-I `"$check`" `"$data`" $sid" -RedirectStandardOutput "$root/out" -RedirectStandardError "$root/err"
    Get-Content "$root/out", "$root/err"
    # Retain the measured token and link outcomes in the job's Checks API record.
    foreach ($line in (Get-Content "$root/out")) {
        if ($line -match 'admin token:|^fixture user created |^symlink creation unavailable:|^host verified:') {
            Write-Output "::notice::$line"
        }
    }
    if ($proc.ExitCode -ne 0) { throw "Standard-user host exited $($proc.ExitCode)" }
} finally {
    Remove-LocalUser -SID $user.SID
    $password.Dispose()
}
