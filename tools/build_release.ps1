param([switch]$SkipBuild, [string]$OutputDirectory = '', [string]$CertificateThumbprint = '')
$ErrorActionPreference = 'Stop'
$projectPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$previousPath = Get-Location
try {
    Set-Location -LiteralPath $projectPath
    & node tools/generate_third_party.mjs --check
    if ($LASTEXITCODE -ne 0) { throw 'Third-party license inventory must be current before packaging.' }
    if (-not $SkipBuild) {
        & npm.cmd run tauri -- build --no-bundle
        if ($LASTEXITCODE -ne 0) { throw 'FileFlow build failed.' }
    }
    $version = (Get-Content -LiteralPath (Join-Path $projectPath 'package.json') -Raw | ConvertFrom-Json).version
    $binary = Join-Path $projectPath 'src-tauri\target\release\fileflow.exe'
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) { throw 'Release executable missing.' }
    $binaryVersion = (Get-Item -LiteralPath $binary).VersionInfo.ProductVersion
    if ($binaryVersion -notlike "$version*") { throw "Executable version $binaryVersion does not match $version." }
    if (-not $OutputDirectory) { $OutputDirectory = Join-Path $projectPath 'releases' }
    $OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
    $releasePath = Join-Path $OutputDirectory "FileFlow-$version-windows-x64"
    New-Item -ItemType Directory -Path $releasePath -Force | Out-Null
    $releaseExe = Join-Path $releasePath 'FileFlow.exe'
    Copy-Item -LiteralPath $binary -Destination $releaseExe -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'README.md') -Destination (Join-Path $releasePath 'README.md') -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'RELEASE_NOTES.md') -Destination (Join-Path $releasePath 'RELEASE_NOTES.md') -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'STATUS.md') -Destination (Join-Path $releasePath 'STATUS.md') -Force
    foreach ($file in @('LICENSE','NOTICE','MPL-SECONDARY-LICENSE-NOTICE','PRIVACY.md','THIRD_PARTY_NOTICES.md','ASSETS.md','TRADEMARKS.md','CONTRIBUTING.md','DCO.txt','SECURITY.md')) { Copy-Item -LiteralPath $file -Destination $releasePath -Force }
    Copy-Item -LiteralPath 'licenses' -Destination $releasePath -Recurse -Force
    $guideDirectory=Join-Path $releasePath 'docs'
    New-Item -ItemType Directory -Path $guideDirectory -Force | Out-Null
    $readmeImages = Join-Path $projectPath 'docs\images'
    if (Test-Path -LiteralPath $readmeImages -PathType Container) {
        Copy-Item -LiteralPath $readmeImages -Destination $guideDirectory -Recurse -Force
    }
    Copy-Item -LiteralPath (Join-Path $projectPath 'docs\滚动布局与固定工具区.md') -Destination $guideDirectory -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'docs\1.0.0-正式版使用说明.md') -Destination $guideDirectory -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'docs\07-冲突与异常处理中心.md') -Destination $guideDirectory -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'docs\08-重复文件检测.md') -Destination $guideDirectory -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'docs\1.12.0-界面减负与记录维护.md') -Destination $guideDirectory -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'docs\1.11.0-侧边投递书签.md') -Destination $guideDirectory -Force
    Copy-Item -LiteralPath (Join-Path $projectPath 'docs\1.10.0-快速投递与系统入口.md') -Destination $guideDirectory -Force
    & (Join-Path $PSScriptRoot 'build_modern_menu.ps1') -OutputDirectory $releasePath -SkipBuild:$SkipBuild -CertificateThumbprint $CertificateThumbprint
    if ($LASTEXITCODE -ne 0) { throw 'Modern entry build failed.' }
    $hash = (Get-FileHash -LiteralPath $releaseExe -Algorithm SHA256).Hash
    $entryHashes=[ordered]@{shellDll=(Get-FileHash -LiteralPath (Join-Path $releasePath 'FileFlow.Shell.dll') -Algorithm SHA256).Hash}
    $identity=Join-Path $releasePath ('modern\'+$(if($CertificateThumbprint){'FileFlow.identity.msix'}else{'FileFlow.identity.unsigned.msix'}))
    if (Test-Path -LiteralPath $identity) { $entryHashes.identity=(Get-FileHash -LiteralPath $identity -Algorithm SHA256).Hash }
    [ordered]@{entrySha256=$entryHashes;modernMenu=$(if($CertificateThumbprint){'signed, Windows trust validation required'}else{'unsigned preparation only, not installed'});product='FileFlow';version=$version;platform='windows-x64';packagedAtUtc=[DateTime]::UtcNow.ToString('o');entrypoint='FileFlow.exe';sha256=$hash;upgrade='Close FileFlow, replace executable, retain AppData. First legacy schema upgrade creates a database backup.'} |
        ConvertTo-Json | Set-Content -LiteralPath (Join-Path $releasePath 'manifest.json') -Encoding utf8
    $cli = Join-Path $releasePath 'FileFlow-CLI.cmd'
    Set-Content -LiteralPath $cli -Value ('@echo off' + "`r`n" + 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0FileFlow-CLI.ps1" %*' + "`r`n" + 'exit /b %errorlevel%' + "`r`n") -Encoding ascii -NoNewline
    $cliScript = Join-Path $releasePath 'FileFlow-CLI.ps1'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'FileFlow-CLI.ps1') -Destination $cliScript -Force
    $zip = Join-Path $OutputDirectory "FileFlow-$version-windows-x64.zip"
    $files = @($releaseExe, (Join-Path $releasePath 'README.md'), (Join-Path $releasePath 'RELEASE_NOTES.md'), (Join-Path $releasePath 'STATUS.md'), (Join-Path $releasePath 'manifest.json'), $cli, $cliScript)
    $files += @('LICENSE','NOTICE','MPL-SECONDARY-LICENSE-NOTICE','PRIVACY.md','THIRD_PARTY_NOTICES.md','ASSETS.md','TRADEMARKS.md','CONTRIBUTING.md','DCO.txt','SECURITY.md','licenses') | ForEach-Object { Join-Path $releasePath $_ }
    $files += @((Join-Path $releasePath 'FileFlow.Shell.dll'),(Join-Path $releasePath 'modern'),$guideDirectory)
    Compress-Archive -LiteralPath $files -DestinationPath $zip -Force
    $archiveHash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
    $checksums = @(
        "$archiveHash  $([IO.Path]::GetFileName($zip))",
        "$hash  FileFlow.exe",
        "$($entryHashes.shellDll)  FileFlow.Shell.dll"
    )
    if (Test-Path -LiteralPath $identity) { $checksums += "$($entryHashes.identity)  modern/$([IO.Path]::GetFileName($identity))" }
    Set-Content -LiteralPath (Join-Path $releasePath 'SHA256SUMS.txt') -Value $checksums -Encoding ascii
    $launcher = '@echo off' + "`r`n" + 'start "" "%~dp0FileFlow.exe"' + "`r`n"
    if ($OutputDirectory -eq (Join-Path $projectPath 'releases')) {
        $rootCli = '@echo off' + "`r`n" + 'call "%~dp0releases\FileFlow-' + $version + '-windows-x64\FileFlow-CLI.cmd" %*' + "`r`n" + 'exit /b %errorlevel%' + "`r`n"
        Set-Content -LiteralPath (Join-Path $projectPath 'FileFlow-CLI.cmd') -Value $rootCli -Encoding ascii -NoNewline
        Set-Content -LiteralPath (Join-Path $projectPath 'Start-FileFlow.cmd') -Value $launcher -Encoding ascii -NoNewline
    }
    try {
        Copy-Item -LiteralPath $releaseExe -Destination (Join-Path $projectPath 'FileFlow.exe') -Force
        Write-Output "Daily entrypoint updated: $(Join-Path $projectPath 'FileFlow.exe')"
    } catch { Write-Warning 'Existing FileFlow.exe is in use. Close it and use the executable inside the new release package.' }
    Write-Output "Release: $zip"
    Write-Output "SHA256: $hash"
} finally { Set-Location -LiteralPath $previousPath }
