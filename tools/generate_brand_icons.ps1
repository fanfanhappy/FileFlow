# SPDX-License-Identifier: GPL-3.0-only
$ErrorActionPreference = 'Stop'
$projectPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$stage = Join-Path $projectPath ('work\brand-icons-' + [guid]::NewGuid().ToString('N'))
Push-Location -LiteralPath $projectPath
try {
    & npx.cmd tauri icon assets/branding/fileflow.svg --output $stage
    if ($LASTEXITCODE -ne 0) { throw 'Brand icon generation failed.' }
    Copy-Item -LiteralPath (Join-Path $stage 'icon.ico') -Destination 'src-tauri/icons/icon.ico' -Force
    Copy-Item -LiteralPath (Join-Path $stage 'icon.png') -Destination 'src-tauri/icons/icon.png' -Force
    Copy-Item -LiteralPath (Join-Path $stage 'icon.png') -Destination 'docs/images/icon.png' -Force
} finally { Pop-Location }
