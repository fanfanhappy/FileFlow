param([string]$Installer = '')
$ErrorActionPreference = 'Stop'
$projectPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$version = (Get-Content -LiteralPath (Join-Path $projectPath 'package.json') -Raw | ConvertFrom-Json).version
if (-not $Installer) { $Installer = Join-Path $projectPath "releases\$version\FileFlow.exe" }
$Installer = [IO.Path]::GetFullPath($Installer)
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\FileFlow'
$preferences = 'HKCU:\Software\fanfanhappy\FileFlow'
$appId = 'HKCU:\Software\Classes\AppUserModelId\app.fileflow.desktop'
$desktopShortcut = Join-Path ([Environment]::GetFolderPath('Desktop')) 'FileFlow.lnk'
$programs = [Environment]::GetFolderPath('Programs')
$startShortcuts = @((Join-Path $programs 'FileFlow.lnk'),(Join-Path $programs 'FileFlow\FileFlow.lnk'))
foreach ($path in (@($registry,$preferences,$appId,$desktopShortcut,(Join-Path $programs 'FileFlow')) + $startShortcuts)) {
    if (Test-Path -LiteralPath $path) { throw "Existing user installation or shortcut must be preserved; automatic test stopped: $path" }
}
if (Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name FileFlow -ErrorAction SilentlyContinue) { throw 'Existing FileFlow autostart must be preserved; automatic test stopped.' }
$scratch = Join-Path $projectPath ('work\installer-test-' + [guid]::NewGuid().ToString('N'))
$installPath = [IO.Path]::GetFullPath((Join-Path $scratch '安装 目录'))
if (-not $installPath.StartsWith(([IO.Path]::GetFullPath((Join-Path $projectPath 'work')) + '\'),[StringComparison]::OrdinalIgnoreCase)) { throw 'Test directory boundary failed.' }
New-Item -ItemType Directory -Path $scratch | Out-Null
function RunInstaller {
    $process = Start-Process -FilePath $Installer -ArgumentList @('/S',"/D=$installPath") -WindowStyle Hidden -PassThru -Wait
    $process.WaitForExit()
    $exitCode = $process.ExitCode
    [ordered]@{time=[DateTime]::UtcNow.ToString('o');processId=$process.Id;exitCode=$exitCode;hasExited=$process.HasExited;binaryExists=(Test-Path -LiteralPath (Join-Path $installPath 'fileflow.exe'))} | ConvertTo-Json -Compress | Add-Content -LiteralPath (Join-Path $scratch 'installer-exits.jsonl') -Encoding UTF8
    if ($null -eq $exitCode) { throw 'Installer exit status was not available; inspect installer-exits.jsonl.' }
    return $exitCode
}
function AssertTrue($Value,[string]$Message) { if (-not $Value) { throw $Message } }
function ExpectedInstalledHash([string]$Path) {
    # Tauri patches UNK to NSS while packing, then restores the build output.
    # Normalize exactly this marker; all other bytes must match the release.
    $bytes = [IO.File]::ReadAllBytes($Path)
    $text = [Text.Encoding]::ASCII.GetString($bytes)
    $prefix = '__TAURI_BUNDLE_TYPE_VAR_'
    $offset = $text.IndexOf($prefix,[StringComparison]::Ordinal)
    AssertTrue ($offset -ge 0 -and $text.IndexOf($prefix,$offset+1,[StringComparison]::Ordinal) -lt 0) 'Unexpected bundle marker count.'
    $offset += $prefix.Length
    AssertTrue ($text.Substring($offset,3) -in @('UNK','NSS')) 'Unexpected bundle type marker.'
    [Text.Encoding]::ASCII.GetBytes('NSS').CopyTo($bytes,$offset)
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($algorithm.ComputeHash($bytes)).Replace('-','') } finally { $algorithm.Dispose() }
}
$checks = [Collections.Generic.List[string]]::new()
$stubProcess = $null
try {
    AssertTrue ((RunInstaller) -eq 0) 'Initial installation failed.'
    $binary = Join-Path $installPath 'fileflow.exe'
    $release = Join-Path $projectPath 'src-tauri\target\release\fileflow.exe'
    $pristine = Join-Path $scratch 'installed-pristine.exe'
    Copy-Item -LiteralPath $binary -Destination $pristine
    AssertTrue ((Get-FileHash -LiteralPath $binary).Hash -eq (ExpectedInstalledHash $release)) 'Installed executable differs beyond the documented NSIS bundle marker.'
    AssertTrue ((Get-Item -LiteralPath $binary).VersionInfo.ProductVersion -like "$version*") 'Installed executable version mismatch.'
    AssertTrue ((Get-ItemProperty -LiteralPath $registry).DisplayVersion -eq $version) 'Uninstall registration version mismatch.'
    AssertTrue ((Get-FileHash -LiteralPath (Join-Path $installPath 'FileFlow.Shell.dll')).Hash -eq (Get-FileHash -LiteralPath (Join-Path $projectPath 'native\fileflow-shell\target\release\fileflow_shell.dll')).Hash) 'Shell resource missing or stale.'
    AssertTrue (Test-Path -LiteralPath (Join-Path $installPath 'modern\FileFlow.identity.unsigned.msix')) 'Unsigned identity resource missing.'
    foreach ($relative in @('LICENSE','NOTICE','PRIVACY.md','THIRD_PARTY_NOTICES.md','docs\3.0.0-安装与升级说明.md','docs\源码构建与分发.md','docs\目标位置与权限闭环.md','docs\投递书签屏幕适配.md','docs\2.1.1-目录刷新与升级说明.md','docs\目录变化与结果新鲜度审查.md','docs\2.1.0-安装与首次使用.md','docs\images\first-use.png')) {
        AssertTrue ((Get-FileHash -LiteralPath (Join-Path $installPath $relative)).Hash -eq (Get-FileHash -LiteralPath (Join-Path $projectPath $relative)).Hash) ('Installed guide or screenshot mismatch: ' + $relative)
    }
    $inventory = Get-Content -LiteralPath (Join-Path $projectPath 'licenses\inventory.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $licenseFiles = @($inventory.packages | ForEach-Object { $_.texts } | ForEach-Object { $_.file } | Select-Object -Unique)
    foreach ($relative in $licenseFiles) {
        AssertTrue ((Get-FileHash -LiteralPath (Join-Path $installPath $relative)).Hash -eq (Get-FileHash -LiteralPath (Join-Path $projectPath $relative)).Hash) ('Installed legal text mismatch: ' + $relative)
    }
    $checks.Add("GPL, privacy, source instructions and all $($licenseFiles.Count) distinct dependency license texts match installed resources")
    $shell = New-Object -ComObject WScript.Shell
    AssertTrue ((Test-Path -LiteralPath $desktopShortcut) -and $shell.CreateShortcut($desktopShortcut).TargetPath -eq $binary) 'Desktop shortcut target mismatch.'
    $startShortcut = $startShortcuts | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    AssertTrue ($startShortcut -and $shell.CreateShortcut($startShortcut).TargetPath -eq $binary) 'Start menu shortcut target mismatch.'
    AssertTrue ($startShortcut -eq (Join-Path $programs 'FileFlow.lnk')) 'Start menu entry must be the fixed FileFlow name in Programs.'
    $checks.Add('Chinese/space install path, exact executable hash/version, helper resources, uninstall registration, desktop/start menu shortcuts')
    $sentinel = Join-Path $installPath '用户保留.txt'
    [IO.File]::WriteAllText($sentinel,'keep-user-created-file')
    # A harmless private process holds the installed path without opening the app or its user data.
    $stub = Join-Path $scratch 'sleep.exe'
    Add-Type -TypeDefinition 'public static class FileFlowInstallerTest { public static void Main() { System.Threading.Thread.Sleep(120000); } }' -OutputAssembly $stub -OutputType WindowsApplication
    Copy-Item -LiteralPath $stub -Destination $binary -Force
    $stubHash = (Get-FileHash -LiteralPath $binary).Hash
    $stubProcess = Start-Process -FilePath $binary -WindowStyle Hidden -PassThru
    Start-Sleep -Milliseconds 400
    AssertTrue ((RunInstaller) -ne 0) 'Running installation was not blocked.'
    $stubProcess.Refresh();AssertTrue (-not $stubProcess.HasExited) 'Installer terminated the private running process.'
    AssertTrue ((Get-FileHash -LiteralPath $binary).Hash -eq $stubHash) 'Blocked upgrade changed executable.'
    $uninstaller = Join-Path $scratch 'uninstall-runner.exe'
    Copy-Item -LiteralPath (Join-Path $installPath 'uninstall.exe') -Destination $uninstaller
    $blocked = Start-Process -FilePath $uninstaller -ArgumentList @('/S',"_?=$installPath") -WindowStyle Hidden -PassThru -Wait
    AssertTrue ($blocked.ExitCode -ne 0) 'Running uninstall was not blocked.'
    $stubProcess.Refresh();AssertTrue (-not $stubProcess.HasExited) 'Uninstaller terminated the private running process.'
    AssertTrue (Test-Path -LiteralPath $registry) 'Blocked uninstall removed registration.'
    $checks.Add('Running upgrade/uninstall reject safely without terminating the private test process')
    Stop-Process -Id $stubProcess.Id -ErrorAction Stop
    $stubProcess.WaitForExit();$stubProcess=$null
    # Restore the actual installed NSS binary, not the build's UNK variant.
    Copy-Item -LiteralPath $pristine -Destination $binary -Force
    AssertTrue ((RunInstaller) -eq 0) 'Closed-app reinstall failed.'
    $actualHash = (Get-FileHash -LiteralPath $binary).Hash
    $expectedHash = ExpectedInstalledHash $release
    if ($actualHash -ne $expectedHash) { Copy-Item -LiteralPath $binary -Destination (Join-Path $scratch 'reinstall-mismatch.exe'); throw "Reinstalled executable hash mismatch. Actual=$actualHash Expected=$expectedHash" }
    AssertTrue ([IO.File]::ReadAllText($sentinel) -eq 'keep-user-created-file') 'Reinstall changed an unowned file.'
    $checks.Add('Closed-app reinstall preserves unrelated files')
    Copy-Item -LiteralPath (Join-Path $installPath 'uninstall.exe') -Destination $uninstaller -Force
    $removed = Start-Process -FilePath $uninstaller -ArgumentList @('/S',"_?=$installPath") -WindowStyle Hidden -PassThru -Wait
    AssertTrue ($removed.ExitCode -eq 0) ('Uninstall failed, exit code: ' + $removed.ExitCode)
    AssertTrue (-not (Test-Path -LiteralPath $binary)) 'Uninstall left executable.'
    AssertTrue (-not (Test-Path -LiteralPath $registry)) 'Uninstall left registration.'
    AssertTrue ([IO.File]::ReadAllText($sentinel) -eq 'keep-user-created-file') 'Uninstall changed an unowned file.'
    AssertTrue (-not (Test-Path -LiteralPath $desktopShortcut)) 'Uninstall left owned desktop shortcut.'
    AssertTrue (-not (Test-Path -LiteralPath $startShortcut)) 'Uninstall left owned start shortcut.'
    $checks.Add('Uninstall removes owned program/registration/shortcuts and preserves unrelated files; no DELETEAPPDATA switch')
    if (Test-Path -LiteralPath $preferences) {
        AssertTrue ((Get-Item -LiteralPath $preferences).GetValue('') -eq $installPath) 'Preference cleanup ownership mismatch.'
        AssertTrue ((Get-ChildItem -LiteralPath $preferences).Count -eq 0) 'Unexpected preference subkeys; cleanup stopped.'
        Remove-Item -LiteralPath $preferences
    }
    $report = [ordered]@{version=$version;installer=$Installer;sha256=(Get-FileHash -LiteralPath $Installer).Hash;scratch=$scratch;checks=$checks;applicationStarted=$false;applicationDataOpened=$false}
    $report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $scratch 'result.json') -Encoding UTF8
    $report | ConvertTo-Json -Depth 5
} finally {
    if ($stubProcess) { $stubProcess.Refresh();if (-not $stubProcess.HasExited) { Stop-Process -Id $stubProcess.Id; $stubProcess.WaitForExit() } }
    # A failed check must not leave an installed test copy behind. Only act on
    # the registration created in this exact scratch path; never on a user install.
    if ((Test-Path -LiteralPath $registry) -and (Test-Path -LiteralPath (Join-Path $installPath 'uninstall.exe'))) {
        $registered = (Get-ItemProperty -LiteralPath $registry).InstallLocation.Trim('"')
        if ($registered -ne $installPath) { throw 'Cleanup refused: installation ownership changed.' }
        $cleanup = Join-Path $scratch 'cleanup-uninstall.exe'
        Copy-Item -LiteralPath (Join-Path $installPath 'uninstall.exe') -Destination $cleanup -Force
        $cleanupProcess = Start-Process -FilePath $cleanup -ArgumentList @('/S',"_?=$installPath") -WindowStyle Hidden -PassThru -Wait
        if ($cleanupProcess.ExitCode -ne 0) { throw 'Test installation cleanup failed.' }
    }
    if (Test-Path -LiteralPath $preferences) {
        if ((Get-Item -LiteralPath $preferences).GetValue('') -ne $installPath -or @(Get-ChildItem -LiteralPath $preferences).Count -ne 0) { throw 'Cleanup refused: preferences ownership changed.' }
        Remove-Item -LiteralPath $preferences
    }
}
