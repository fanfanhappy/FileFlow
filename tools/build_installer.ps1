param([string]$OutputDirectory = '', [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$projectPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$previousPath = Get-Location
try {
    Set-Location -LiteralPath $projectPath
    & node tools/generate_third_party.mjs --check
    if ($LASTEXITCODE -ne 0) { throw 'Third-party license inventory must be current before packaging.' }
    $version = (Get-Content -LiteralPath 'package.json' -Raw | ConvertFrom-Json).version
    $stage = Join-Path $projectPath ('work\installer-resources-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $stage -Force | Out-Null
    & (Join-Path $PSScriptRoot 'build_modern_menu.ps1') -OutputDirectory $stage -SkipBuild:$SkipBuild
    if ($LASTEXITCODE -ne 0) { throw 'Shell resources build failed.' }
    foreach ($file in @('README.md','RELEASE_NOTES.md','STATUS.md','LICENSE','NOTICE','MPL-SECONDARY-LICENSE-NOTICE','PRIVACY.md','THIRD_PARTY_NOTICES.md','ASSETS.md','TRADEMARKS.md','CONTRIBUTING.md','DCO.txt','SECURITY.md')) { Copy-Item -LiteralPath $file -Destination $stage }
    Copy-Item -LiteralPath 'licenses' -Destination $stage -Recurse
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'FileFlow-CLI.ps1') -Destination $stage
    $cli = '@echo off' + "`r`n" + 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0FileFlow-CLI.ps1" %*' + "`r`n" + 'exit /b %errorlevel%' + "`r`n"
    [IO.File]::WriteAllText((Join-Path $stage 'FileFlow-CLI.cmd'),$cli,[Text.Encoding]::ASCII)
    $guideDirectory = Join-Path $stage 'docs'
    New-Item -ItemType Directory -Path $guideDirectory | Out-Null
    foreach ($file in @('3.1.0-安装与升级说明.md','源码构建与分发.md','目标位置与权限闭环.md','投递书签屏幕适配.md','2.1.0-安装与首次使用.md')) {
        Copy-Item -LiteralPath (Join-Path $projectPath "docs\$file") -Destination $guideDirectory
    }
    Copy-Item -LiteralPath (Join-Path $projectPath 'docs\images') -Destination $guideDirectory -Recurse
    $resources = [ordered]@{}
    Get-ChildItem -LiteralPath $stage -File -Recurse | ForEach-Object { $resources[$_.FullName] = $_.FullName.Substring($stage.Length+1).Replace('\','/') }
    $config = Join-Path $projectPath ('work\installer-config-' + [guid]::NewGuid().ToString('N') + '.json')
    [IO.File]::WriteAllText($config,(@{bundle=@{active=$true;targets=@('nsis');resources=$resources}} | ConvertTo-Json -Depth 10),[Text.UTF8Encoding]::new($false))
    if ($SkipBuild) {
        $existing = Join-Path $projectPath 'src-tauri\target\release\fileflow.exe'
        if (-not (Test-Path -LiteralPath $existing) -or (Get-Item -LiteralPath $existing).VersionInfo.ProductVersion -notlike "$version*") { throw 'Matching release executable required for SkipBuild.' }
        & npm.cmd run tauri -- bundle --bundles nsis --config $config
    } else { & npm.cmd run tauri -- build --bundles nsis --config $config }
    if ($LASTEXITCODE -ne 0) { throw 'NSIS installer build failed.' }
    $built = Join-Path $projectPath "src-tauri\target\release\bundle\nsis\FileFlow_${version}_x64-setup.exe"
    if (-not (Test-Path -LiteralPath $built -PathType Leaf)) { throw "Installer not found: $built" }
    if (-not $OutputDirectory) { $OutputDirectory = Join-Path $projectPath "releases\$version" }
    $OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
    New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
    $installer = Join-Path $OutputDirectory "FileFlow-$version-x64-setup.exe"
    if (Test-Path -LiteralPath $installer) { throw 'Installer output already exists; use a new output directory to preserve it.' }
    Copy-Item -LiteralPath $built -Destination $installer -Force
    $exe = Join-Path $projectPath 'src-tauri\target\release\fileflow.exe'
    if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -notlike "$version*") { throw 'Built executable version mismatch.' }
    try { Copy-Item -LiteralPath $exe -Destination (Join-Path $projectPath 'FileFlow.exe') -Force }
    catch { Write-Warning 'Local FileFlow.exe is in use; the installer is ready. Exit the old program before installing.' }
    $hash = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash
    $checksums = "$hash  $([IO.Path]::GetFileName($installer))"
    [IO.File]::WriteAllText((Join-Path $OutputDirectory 'SHA256SUMS.txt'),$checksums+"`r`n",[Text.Encoding]::ASCII)
    Write-Output "Installer: $installer"
    Write-Output "SHA256: $hash"
    Write-Output 'Unsigned installer; no installation, system entry registration, signing trust or GitHub publication was performed.'
} finally {
    if ($stage -and (Test-Path -LiteralPath $stage)) { Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue }
    if ($config -and (Test-Path -LiteralPath $config)) { Remove-Item -LiteralPath $config -Force -ErrorAction SilentlyContinue }
    Set-Location -LiteralPath $previousPath
}
