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
    $targetPath = [IO.Path]::GetFullPath($entrypoint)
    $running = @(Get-CimInstance Win32_Process -Filter "Name = 'FileFlow.exe'" -ErrorAction SilentlyContinue | Where-Object {
        $_.ExecutablePath -and ([IO.Path]::GetFullPath($_.ExecutablePath) -ieq $targetPath)
    })
    if ($running.Count -gt 0) {
        Write-Output "Stopping $($running.Count) running instance(s) of $targetPath (dev local override) ..."
        foreach ($procInfo in $running) {
            $proc = Get-Process -Id $procInfo.ProcessId -ErrorAction SilentlyContinue
            if ($proc -and $proc.MainWindowHandle -ne [IntPtr]::Zero) {
                $null = $proc.CloseMainWindow()
            }
        }
        $deadline = (Get-Date).AddSeconds(2)
        while ((Get-Date) -lt $deadline) {
            $alive = @($running | ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue } | Where-Object { $_ -and -not $_.HasExited })
            if ($alive.Count -eq 0) { break }
            Start-Sleep -Milliseconds 150
        }
        $forcedCount = 0
        foreach ($procInfo in $running) {
            $proc = Get-Process -Id $procInfo.ProcessId -ErrorAction SilentlyContinue
            if ($proc -and -not $proc.HasExited) {
                Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
                $forcedCount++
            }
        }
        if ($forcedCount -gt 0) {
            Write-Warning "Force-terminated $forcedCount instance(s) after 2s wait (unsaved UI drafts may be lost; any in-flight batch will enter interrupt recovery on next launch)."
        } else {
            Write-Output 'Existing instance(s) exited gracefully.'
        }
        $waitExit = (Get-Date).AddSeconds(5)
        while ((Get-Date) -lt $waitExit) {
            $alive = @($running | ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue } | Where-Object { $_ -and -not $_.HasExited })
            if ($alive.Count -eq 0) { break }
            Start-Sleep -Milliseconds 150
        }
    }
    $copied = $false
    for ($attempt = 1; $attempt -le 10; $attempt++) {
        try {
            Copy-Item -LiteralPath $binary -Destination $entrypoint -Force
            $copied = $true
            break
        } catch {
            if ($attempt -eq 10) { throw "Cannot update FileFlow.exe after stopping matching process: $($_.Exception.Message)" }
            Start-Sleep -Milliseconds 200
        }
    }
    if (-not $copied) { throw 'Failed to copy FileFlow.exe.' }
    $hash = (Get-FileHash -LiteralPath $entrypoint -Algorithm SHA256).Hash
    if ($hash -ne (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash) { throw 'Copied executable checksum mismatch.' }
    Write-Output "Local GUI ready: $entrypoint"
    Write-Output "SHA256: $hash"
    Write-Output 'No ZIP, release tag, GitHub release, or application data was changed.'
} finally { Set-Location -LiteralPath $previousPath }
