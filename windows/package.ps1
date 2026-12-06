# Builds the Windows downloads into an output folder:
#   RedStringNews-windows-x64-setup.exe   the installer (windows/installer/RedStringNews.iss)
#   RedStringNews-windows-x64.zip         the same app as a folder to unzip and run
# Usage: pwsh windows/package.ps1 -Version 1.2.3 -Out dist
# Needs the .NET SDK and Inno Setup 6 (ISCC.exe on PATH or in its usual install folders).
param(
    [string]$Version = "0.0.0",
    [string]$Out = "dist"
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
# A folder of its own, so a copy of the app running from windows/out/RedStringNews is left alone.
$app = Join-Path $root "windows/out/package/RedStringNews"
if (Test-Path $app) { Remove-Item -Recurse -Force $app }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path

dotnet publish (Join-Path $root "windows/RedString/RedString.csproj") -c Release -o $app -p:Version=$Version
if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed" }

$zip = Join-Path $Out "RedStringNews-windows-x64.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path $app -DestinationPath $zip

$iscc = @(
    (Get-Command ISCC.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
    (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6/ISCC.exe"),
    (Join-Path $env:ProgramFiles "Inno Setup 6/ISCC.exe"),
    (Join-Path $env:LOCALAPPDATA "Programs/Inno Setup 6/ISCC.exe")
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 is not installed (ISCC.exe not found)." }

& $iscc /Q "/DAppVersion=$Version" "/DSource=$app" "/O$Out" (Join-Path $root "windows/installer/RedStringNews.iss")
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
Get-ChildItem $Out -Filter "RedStringNews-windows-*" | ForEach-Object { "{0}  {1:N1} MB" -f $_.Name, ($_.Length / 1MB) }
