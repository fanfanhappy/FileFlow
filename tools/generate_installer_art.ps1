$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$projectPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$destination = Join-Path $projectPath 'src-tauri\installer-assets'
New-Item -ItemType Directory -Path $destination -Force | Out-Null
function Brush([string]$Color) { return [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($Color)) }
function Text($Graphics,[string]$Value,[single]$Size,[string]$Color,[single]$X,[single]$Y,[bool]$Bold=$false) {
    $style = if ($Bold) { [Drawing.FontStyle]::Bold } else { [Drawing.FontStyle]::Regular }
    $font = [Drawing.Font]::new('Microsoft YaHei UI',$Size,$style,[Drawing.GraphicsUnit]::Pixel)
    $brush = Brush $Color
    try { $Graphics.DrawString($Value,$font,$brush,$X,$Y) } finally { $font.Dispose(); $brush.Dispose() }
}
function Folder($Graphics,[single]$X,[single]$Y,[single]$Scale,[string]$Color) {
    $pen = [Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml($Color),2*$Scale)
    try {
        $points = [Drawing.PointF[]]@([Drawing.PointF]::new($X,$Y+5*$Scale),[Drawing.PointF]::new($X,$Y),[Drawing.PointF]::new($X+10*$Scale,$Y),[Drawing.PointF]::new($X+14*$Scale,$Y+5*$Scale),[Drawing.PointF]::new($X+29*$Scale,$Y+5*$Scale),[Drawing.PointF]::new($X+29*$Scale,$Y+24*$Scale),[Drawing.PointF]::new($X,$Y+24*$Scale),[Drawing.PointF]::new($X,$Y+5*$Scale))
        $Graphics.DrawLines($pen,$points)
    } finally { $pen.Dispose() }
}
function Canvas([string]$Name,[int]$Width,[int]$Height,$Draw) {
    # A 3x source stays crisp when the native installer scales at high DPI.
    $bitmap = [Drawing.Bitmap]::new($Width*3,$Height*3,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $graphics.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $graphics.ScaleTransform(3,3)
        & $Draw $graphics
        $bitmap.Save((Join-Path $destination $Name),[Drawing.Imaging.ImageFormat]::Bmp)
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
}
Canvas 'sidebar.bmp' 164 314 {
    param($g)
    $gradient = [Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.Rectangle]::new(0,0,164,314),[Drawing.ColorTranslator]::FromHtml('#1E293B'),[Drawing.ColorTranslator]::FromHtml('#172033'),90)
    try { $g.FillRectangle($gradient,0,0,164,314) } finally { $gradient.Dispose() }
    Folder $g 22 28 1 '#A5B4FC'
    Text $g 'FileFlow' 21 '#FFFFFF' 21 69 $true
    Text $g '整理，有序可循。' 12 '#E2E8F0' 22 103
    Text $g '从一个文件夹开始' 10 '#94A3B8' 22 126
    $line = [Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml('#334155'),1)
    try { $g.DrawLine($line,22,171,142,171) } finally { $line.Dispose() }
    Folder $g 25 194 0.62 '#60A5FA'
    Folder $g 68 194 0.62 '#34D399'
    Folder $g 111 194 0.62 '#FBBF24'
    Text $g '扫描  /  预览  /  确认' 10 '#E2E8F0' 22 237
    Text $g '本地处理 · 明确授权' 9 '#94A3B8' 22 281
}
Canvas 'header.bmp' 150 57 {
    param($g)
    $g.Clear([Drawing.Color]::White)
    Folder $g 15 15 0.8 '#3B5BDB'
    Text $g 'FileFlow' 18 '#0F172A' 51 11 $true
    Text $g '让文件各归其位' 9 '#64748B' 52 34
}
Write-Output 'Generated installer sidebar and header bitmaps from source drawing instructions.'
