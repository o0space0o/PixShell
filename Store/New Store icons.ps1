param(
    [Parameter(Mandatory)]
    [string] $Destination
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function Add-Emitter($Graphics, [single] $X, [single] $Y, [single] $Radius, [System.Drawing.Color] $Color) {
    $brush = [System.Drawing.SolidBrush]::new($Color)
    try {
        $Graphics.FillEllipse($brush, [single] ($X - $Radius), [single] ($Y - $Radius), [single] (2 * $Radius), [single] (2 * $Radius))
    } finally {
        $brush.Dispose()
    }
}

$sizes = [ordered] @{
    'Square44x44Logo.png' = 44
    'Square150x150Logo.png' = 150
    'StoreLogo.png' = 50
}

$plate = [System.Drawing.Color]::FromArgb(255, 13, 14, 17)
$orbit = [System.Drawing.Color]::FromArgb(255, 245, 201, 145)
$inner = [System.Drawing.Color]::FromArgb(255, 143, 125, 102)
$core = [System.Drawing.Color]::FromArgb(255, 252, 247, 235)

New-Item -ItemType Directory -Path $Destination | Out-Null
foreach ($icon in $sizes.GetEnumerator()) {
    $size = $icon.Value
    $sample = [System.Drawing.Bitmap]::new(4 * $size, 4 * $size)
    $image = [System.Drawing.Bitmap]::new($size, $size)
    $draw = [System.Drawing.Graphics]::FromImage($sample)
    $resolve = [System.Drawing.Graphics]::FromImage($image)
    $plateBrush = [System.Drawing.SolidBrush]::new($plate)
    $shape = [System.Drawing.Drawing2D.GraphicsPath]::new()
    try {
        $draw.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $draw.ScaleTransform([single] (4 * $size / 100), [single] (4 * $size / 100))
        foreach ($corner in @(@(4, 4, 180), @(76, 4, 270), @(76, 76, 0), @(4, 76, 90))) {
            $shape.AddArc([single] $corner[0], [single] $corner[1], 20, 20, [single] $corner[2], 90)
        }
        $shape.CloseFigure()
        $draw.FillPath($plateBrush, $shape)

        # Match the native caption mark: a particle ring and a tilted orbit.
        for ($i = 0; $i -lt 24; $i++) {
            $angle = 2 * [Math]::PI * $i / 24
            Add-Emitter $draw (50 + 21 * [Math]::Cos($angle)) (50 + 21 * [Math]::Sin($angle)) 1.55 $inner
        }
        for ($i = 0; $i -lt 18; $i++) {
            $angle = 2 * [Math]::PI * $i / 18
            $x = 35 * [Math]::Cos($angle)
            $y = 35 * 0.39 * [Math]::Sin($angle)
            $radius = if ($i -eq 2) { 4.5 } else { 2.45 }
            Add-Emitter $draw (50 + 0.8 * $x + 0.6 * $y) (50 - 0.6 * $x + 0.8 * $y) $radius $orbit
        }
        Add-Emitter $draw 50 50 4.6 $core

        $resolve.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $resolve.DrawImage($sample, 0, 0, $size, $size)
        $image.Save((Join-Path $Destination $icon.Key), [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $shape.Dispose()
        $plateBrush.Dispose()
        $draw.Dispose()
        $resolve.Dispose()
        $image.Dispose()
        $sample.Dispose()
    }
}
