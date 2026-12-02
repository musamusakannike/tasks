param(
    [Parameter(Mandatory = $true)][string]$BinaryPath,
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$OutDir = "dist"
)

$ErrorActionPreference = "Stop"
$CleanVersion = $Version.TrimStart("v")
$ZipName = "Codiac-Tasks-$CleanVersion-windows-x86_64.zip"
$StageDir = Join-Path $OutDir "Codiac-Tasks-$CleanVersion-windows-x86_64"

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

Copy-Item $BinaryPath (Join-Path $StageDir "codiac-tasks.exe")
Copy-Item "README.md" (Join-Path $StageDir "README.md")

$ZipPath = Join-Path $OutDir $ZipName
if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
Compress-Archive -Path "$StageDir\*" -DestinationPath $ZipPath -CompressionLevel Optimal
Remove-Item -Recurse -Force $StageDir

Get-Item $ZipPath | Format-Table Name, Length
