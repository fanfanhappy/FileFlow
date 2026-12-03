# Preserve arguments and UTF-8 output from the Windows GUI executable.
$fileFlowPreviousEncoding = [Console]::OutputEncoding
$fileFlowExitCode = 2
try {
    [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding
    $fileFlowExecutable = Join-Path $PSScriptRoot 'FileFlow.exe'
    & $fileFlowExecutable @args | Out-Default
    $fileFlowExitCode = $LASTEXITCODE
} finally {
    [Console]::OutputEncoding = $fileFlowPreviousEncoding
}
exit $fileFlowExitCode
