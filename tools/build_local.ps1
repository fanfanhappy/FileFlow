$ErrorActionPreference = 'Stop'
$projectPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$previousPath = Get-Location
try {
    Set-Location -LiteralPath $projectPath
    # Compile the current frontend into a GUI executable, without packaging.
    & npm.cmd run tauri -- build --no-bundle
    if ($LASTEXITCODE -ne 0) { throw 'FileFlow local build failed; existing entrypoint was not replaced.' }
    $binary = Join-Path $projectPath 'src-tauri\target\release\fileflow.exe'
    $version = (Get-Content -LiteralPath (Join-Path $projectPath 'package.json') -Raw | ConvertFrom-Json).version
    if ((Get-Item -LiteralPath $binary).VersionInfo.ProductVersion -notlike "$version*") { throw 'Executable version does not match package.json.' }
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($binary))
    try {
        if ($reader.ReadUInt16() -ne 0x5A4D) { throw 'Invalid Windows executable.' }
        $reader.BaseStream.Position = 0x3C
        $peOffset = $reader.ReadInt32()
        $reader.BaseStream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x4550) { throw 'Invalid PE header.' }
        $reader.BaseStream.Position = $peOffset + 24 + 68
        if ($reader.ReadUInt16() -ne 2) { throw 'Expected Windows GUI subsystem; refusing a console executable.' }
    } finally { $reader.Dispose() }
    $entrypoint = Join-Path $projectPath 'FileFlow.exe'
    try { Copy-Item -LiteralPath $binary -Destination $entrypoint -Force }
    catch { throw 'Cannot update FileFlow.exe. Exit that program from its tray menu, then rerun this script. No process was terminated.' }
    $hash = (Get-FileHash -LiteralPath $entrypoint -Algorithm SHA256).Hash
    if ($hash -ne (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash) { throw 'Copied executable checksum mismatch.' }
    Write-Output "Local GUI ready: $entrypoint"
    Write-Output "SHA256: $hash"
    Write-Output 'No ZIP, release tag, GitHub release, or application data was changed. Exit the old process before opening this executable.'
} finally { Set-Location -LiteralPath $previousPath }
