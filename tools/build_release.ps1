param([switch]$SkipBuild, [string]$OutputDirectory = '')
$ErrorActionPreference = 'Stop'
$projectPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$previousPath = Get-Location
try {
    Set-Location -LiteralPath $projectPath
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
    $hash = (Get-FileHash -LiteralPath $releaseExe -Algorithm SHA256).Hash
    [ordered]@{product='FileFlow';version=$version;platform='windows-x64';packagedAtUtc=[DateTime]::UtcNow.ToString('o');entrypoint='FileFlow.exe';sha256=$hash;upgrade='Close FileFlow, replace executable, retain AppData. First legacy schema upgrade creates a database backup.'} |
        ConvertTo-Json | Set-Content -LiteralPath (Join-Path $releasePath 'manifest.json') -Encoding utf8
    $cli = Join-Path $releasePath 'FileFlow-CLI.cmd'
    Set-Content -LiteralPath $cli -Value ('@echo off' + "`r`n" + 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0FileFlow-CLI.ps1" %*' + "`r`n" + 'exit /b %errorlevel%' + "`r`n") -Encoding ascii -NoNewline
    $cliScript = Join-Path $releasePath 'FileFlow-CLI.ps1'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'FileFlow-CLI.ps1') -Destination $cliScript -Force
    $zip = Join-Path $OutputDirectory "FileFlow-$version-windows-x64.zip"
    $files = @($releaseExe, (Join-Path $releasePath 'README.md'), (Join-Path $releasePath 'RELEASE_NOTES.md'), (Join-Path $releasePath 'manifest.json'), $cli, $cliScript)
    Compress-Archive -LiteralPath $files -DestinationPath $zip -Force
    $launcher = '@echo off' + "`r`n" + 'start "" "%~dp0releases\FileFlow-' + $version + '-windows-x64\FileFlow.exe"' + "`r`n"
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
