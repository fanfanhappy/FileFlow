param([Parameter(Mandatory=$true)][string]$OutputDirectory,[string]$CertificateThumbprint='', [switch]$SkipBuild)
$ErrorActionPreference='Stop'
$projectPath=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$outputPath=[IO.Path]::GetFullPath($OutputDirectory)
New-Item -ItemType Directory -Path $outputPath -Force | Out-Null
if (-not $SkipBuild) { & cargo build --manifest-path (Join-Path $projectPath 'native\fileflow-shell\Cargo.toml') --release; if ($LASTEXITCODE -ne 0) { throw 'Modern menu DLL build failed.' } }
$dll=Join-Path $outputPath 'FileFlow.Shell.dll'
Copy-Item -LiteralPath (Join-Path $projectPath 'native\fileflow-shell\target\release\fileflow_shell.dll') -Destination $dll -Force
$version=(Get-Content -LiteralPath (Join-Path $projectPath 'package.json') -Raw | ConvertFrom-Json).version
$layout=Join-Path $projectPath ('work\modern-layout-'+[guid]::NewGuid().ToString('N'))
try {
$assets=Join-Path $layout 'Assets'; New-Item -ItemType Directory -Path $assets -Force | Out-Null
$manifest=(Get-Content -LiteralPath (Join-Path $projectPath 'native\fileflow-shell\package\AppxManifest.xml.in') -Raw -Encoding UTF8).Replace('@VERSION@',"$version.0")
[IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'),$manifest,[Text.UTF8Encoding]::new($false))
Add-Type -AssemblyName System.Drawing
$icon=[Drawing.Image]::FromFile((Join-Path $projectPath 'src-tauri\icons\icon.png'))
try { foreach ($item in @(@('Square150.png',150),@('Square44.png',44),@('StoreLogo.png',50))) { $size=[int]$item[1];$bmp=[Drawing.Bitmap]::new($size,$size);$g=[Drawing.Graphics]::FromImage($bmp);try{$g.Clear([Drawing.Color]::Transparent);$g.InterpolationMode=[Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic;$g.DrawImage($icon,0,0,$size,$size);$bmp.Save((Join-Path $assets $item[0]),[Drawing.Imaging.ImageFormat]::Png)}finally{$g.Dispose();$bmp.Dispose()} } } finally { $icon.Dispose() }
$modern=Join-Path $outputPath 'modern'
if (Test-Path -LiteralPath $modern) {
 $ownedManifest=Join-Path $modern 'AppxManifest.xml'
 if (-not (Test-Path -LiteralPath $ownedManifest -PathType Leaf) -or (Get-Item -LiteralPath $ownedManifest).Length -gt 262144 -or -not ([IO.File]::ReadAllText($ownedManifest,[Text.Encoding]::UTF8)).Contains('Name="FileFlow.ContextMenu"')) { throw 'Existing modern directory is not recognized as FileFlow output; choose an empty output directory.' }
 $resolvedModern=[IO.Path]::GetFullPath($modern)
 $archive=[IO.Path]::GetFullPath((Join-Path $projectPath ('work\modern-previous-'+[guid]::NewGuid().ToString('N'))))
 $workPrefix=[IO.Path]::GetFullPath((Join-Path $projectPath 'work'))+[IO.Path]::DirectorySeparatorChar
 if ($resolvedModern -ne (Join-Path $outputPath 'modern') -or -not $archive.StartsWith($workPrefix,[StringComparison]::OrdinalIgnoreCase)) { throw 'Build artifact archive boundary check failed.' }
 Move-Item -LiteralPath $resolvedModern -Destination $archive -ErrorAction Stop
}
New-Item -ItemType Directory -Path $modern -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $layout 'AppxManifest.xml') -Destination (Join-Path $modern 'AppxManifest.xml') -Force
Copy-Item -LiteralPath (Join-Path $projectPath 'docs\1.10.0-快速投递与系统入口.md') -Destination (Join-Path $modern '使用与签名说明.md') -Force
$sdkBase=Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$sdk=Get-ChildItem -LiteralPath $sdkBase -Directory -ErrorAction SilentlyContinue | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'x64\makeappx.exe') } | Sort-Object Name -Descending | Select-Object -First 1
if (-not $sdk) { Write-Warning 'Windows SDK MakeAppx is unavailable; shipped DLL and manifest only.';return }
$makeAppx=Join-Path $sdk.FullName 'x64\makeappx.exe'
$unsigned=Join-Path $modern 'FileFlow.identity.unsigned.msix'
& $makeAppx pack /d $layout /p $unsigned /nv /o; if ($LASTEXITCODE -ne 0) { throw 'Identity package build failed.' }
if ($CertificateThumbprint) {
 $certificate=Get-Item -LiteralPath "Cert:\CurrentUser\My\$CertificateThumbprint"
 if ($certificate.Subject -ne 'CN=FileFlow' -or -not $certificate.HasPrivateKey) { throw 'The certificate must have subject CN=FileFlow and a usable private key.' }
 $signTool=Join-Path $sdk.FullName 'x64\signtool.exe'
 & $signTool sign /sha1 $CertificateThumbprint /fd SHA256 $dll; if ($LASTEXITCODE -ne 0) { throw 'DLL signing failed.' }
 $signed=Join-Path $modern 'FileFlow.identity.msix';Copy-Item -LiteralPath $unsigned -Destination $signed -Force
 & $signTool sign /sha1 $CertificateThumbprint /fd SHA256 $signed; if ($LASTEXITCODE -ne 0) { throw 'Identity package signing failed.' }
 Write-Output 'Signed identity created; Windows still validates publisher trust at installation.'
} else { Write-Output 'Unsigned identity created. Modern menu installation remains unavailable until a trusted signed identity is provided.' }
} finally {
 if ($layout -and (Test-Path -LiteralPath $layout)) { Remove-Item -LiteralPath $layout -Recurse -Force -ErrorAction SilentlyContinue }
}
