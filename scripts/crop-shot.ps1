param(
  [Parameter(Mandatory = $true)][string]$src,
  [Parameter(Mandatory = $true)][string]$dst,
  [Parameter(Mandatory = $true)][int]$w,
  [Parameter(Mandatory = $true)][int]$h
)

Add-Type -AssemblyName System.Drawing

$source = [System.Drawing.Image]::FromFile((Resolve-Path $src))
$bitmap = New-Object System.Drawing.Bitmap $w, $h
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.DrawImage(
  $source,
  (New-Object System.Drawing.Rectangle 0, 0, $w, $h),
  (New-Object System.Drawing.Rectangle 0, 0, $w, $h),
  [System.Drawing.GraphicsUnit]::Pixel
)
$bitmap.Save((Join-Path (Get-Location) $dst), [System.Drawing.Imaging.ImageFormat]::Png)
$graphics.Dispose()
$bitmap.Dispose()
$source.Dispose()

Write-Output "cropped $src -> $dst (${w}x${h})"
