param(
    [Parameter(Mandatory=$true)][ValidateSet('Lock','Grow','Append','Create','Large')][string]$Mode,
    [Parameter(Mandatory=$true)][string]$Path,
    [int]$Seconds = 3,
    [int]$Chunks = 10,
    [int]$Megabytes = 256
)
# Invoked manually by the tester. This script never starts FileFlow or evaluates a test.
$ErrorActionPreference = 'Stop'
$fileFlowFixtureRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
if (-not (Test-Path -LiteralPath (Join-Path $fileFlowFixtureRoot '.fileflow-manual-dataset.json') -PathType Leaf)) {
    throw 'Run the copied helper inside a generated dataset, not the repository template.'
}
$fileFlowPath = [IO.Path]::GetFullPath($Path)
if (-not $fileFlowPath.StartsWith($fileFlowFixtureRoot.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Only paths inside this generated manual-test dataset are allowed.'
}
$fileFlowProbe = $fileFlowPath
while ($fileFlowProbe.Length -ge $fileFlowFixtureRoot.Length) {
    if (Test-Path -LiteralPath $fileFlowProbe) {
        $fileFlowItem = Get-Item -LiteralPath $fileFlowProbe -Force
        if (($fileFlowItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Reparse-point paths are not allowed in this helper.' }
    }
    if ($fileFlowProbe -eq $fileFlowFixtureRoot) { break }
    $fileFlowProbe = [IO.Path]::GetDirectoryName($fileFlowProbe)
}
if ($Mode -eq 'Lock') {
    $fileFlowStream = [IO.File]::Open($fileFlowPath,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::None)
    try { Write-Host 'Exclusive lock held. Perform the manual case, then press Enter here to release.'; Read-Host | Out-Null }
    finally { $fileFlowStream.Dispose() }
    exit
}
if ($Mode -eq 'Append') {
    if (-not (Test-Path -LiteralPath $fileFlowPath -PathType Leaf)) { throw 'The sample must already exist.' }
    [IO.File]::AppendAllText($fileFlowPath,"`r`nMANUALLY_CHANGED_BY_TESTER`r`n",[Text.Encoding]::UTF8)
    Write-Host 'Fixture changed. No FileFlow operation was performed.'
    exit
}
$fileFlowParent = [IO.Path]::GetDirectoryName($fileFlowPath)
if (-not (Test-Path -LiteralPath $fileFlowParent -PathType Container)) { throw 'Select an existing sample directory.' }
if ($Mode -eq 'Create') {
    $fileFlowStream = [IO.File]::Open($fileFlowPath,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
    try { $fileFlowBytes=[Text.Encoding]::UTF8.GetBytes('NEW_MANUAL_MONITOR_SAMPLE'); $fileFlowStream.Write($fileFlowBytes,0,$fileFlowBytes.Length) }
    finally { $fileFlowStream.Dispose() }
    exit
}
if ($Chunks -lt 1 -or $Chunks -gt 600 -or $Seconds -lt 1 -or $Seconds -gt 60) { throw 'Chunks: 1..600; Seconds: 1..60.' }
if ($Megabytes -lt 1 -or $Megabytes -gt 4096) { throw 'Megabytes: 1..4096.' }
$fileFlowCount = if ($Mode -eq 'Large') { $Megabytes } else { $Chunks }
$fileFlowDrive = New-Object -TypeName System.IO.DriveInfo -ArgumentList ([IO.Path]::GetPathRoot($fileFlowPath))
if ($fileFlowDrive.AvailableFreeSpace -lt (($fileFlowCount * 1MB * 2) + 1GB)) { throw 'Insufficient safety margin: no sample was written.' }
$fileFlowBuffer = New-Object byte[] (1MB)
if ($Mode -eq 'Grow') {
    # Release the writer between chunks: early processing must not be hidden by a permanent writer lock.
    $fileFlowStream = [IO.File]::Open($fileFlowPath,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
    $fileFlowStream.Dispose()
    for ($fileFlowIndex=0; $fileFlowIndex -lt $fileFlowCount; $fileFlowIndex++) {
        $fileFlowStream = [IO.File]::Open($fileFlowPath,[IO.FileMode]::Open,[IO.FileAccess]::Write,[IO.FileShare]::Read)
        try {
            $fileFlowStream.Seek(0,[IO.SeekOrigin]::End) | Out-Null
            $fileFlowBuffer[0]=[byte]($fileFlowIndex % 251)
            $fileFlowStream.Write($fileFlowBuffer,0,$fileFlowBuffer.Length)
            $fileFlowStream.Flush($true)
        } finally { $fileFlowStream.Dispose() }
        Write-Host ('Written {0}/{1} MiB; writer released between chunks.' -f ($fileFlowIndex+1),$fileFlowCount)
        Start-Sleep -Seconds $Seconds
    }
    if (-not $fileFlowPath.EndsWith('.part',[StringComparison]::OrdinalIgnoreCase)) { Write-Host 'Finished without final rename.'; exit }
    $fileFlowFinal = $fileFlowPath.Substring(0,$fileFlowPath.Length-5)
    [IO.File]::Move($fileFlowPath,$fileFlowFinal)
    Write-Host ('Download simulation finished: ' + $fileFlowFinal)
    exit
}
$fileFlowStream = [IO.File]::Open($fileFlowPath,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
try {
    for ($fileFlowIndex=0; $fileFlowIndex -lt $fileFlowCount; $fileFlowIndex++) {
        $fileFlowBuffer[0]=[byte]($fileFlowIndex % 251)
        $fileFlowStream.Write($fileFlowBuffer,0,$fileFlowBuffer.Length)
        $fileFlowStream.Flush($true)
        Write-Host ('Written {0}/{1} MiB' -f ($fileFlowIndex+1),$fileFlowCount)
    }
} finally { $fileFlowStream.Dispose() }
