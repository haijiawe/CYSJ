# 生成可直接双击运行的 CYSJ 桌面运行目录（Tauri 3 预览版壳 + dimworld-cli + web 资源）。
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-desktop.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-desktop.ps1 -Release
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-desktop.ps1 -SkipBundles
#
# 产物默认在 target/desktop-bundle/CYSJ/，目录内结构：
#   dimworld-desktop.exe  桌面壳
#   dimworld-cli.exe      本地后端
#   web/                  已构建的前端页面与 dist 资源
param(
    [switch]$Release,
    [switch]$SkipBundles
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $SkipBundles) {
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'web\build-bundles.ps1')
    if ($LASTEXITCODE -ne 0) { throw 'web/build-bundles.ps1 failed' }
}

foreach ($required in @('web\index.html', 'web\assets\dist\app.bundle.js')) {
    if (-not (Test-Path -LiteralPath (Join-Path $root $required))) {
        throw "缺少 $required；请先运行 web/build-bundles.ps1，或去掉 -SkipBundles"
    }
}

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$profile = if ($Release) { 'release' } else { 'debug' }
$profileArgs = if ($Release) { @('--release') } else { @() }

cargo build -p dimworld-cli --target-dir $targetDir @profileArgs
if ($LASTEXITCODE -ne 0) { throw 'cargo build dimworld-cli failed' }

cargo build --manifest-path (Join-Path $root 'src-tauri\Cargo.toml') --target-dir $targetDir @profileArgs
if ($LASTEXITCODE -ne 0) { throw 'cargo build dimworld-desktop failed' }

$binDir = Join-Path $targetDir $profile
$desktopExe = Join-Path $binDir 'dimworld-desktop.exe'
$cliExe = Join-Path $binDir 'dimworld-cli.exe'
foreach ($exe in @($desktopExe, $cliExe)) {
    if (-not (Test-Path -LiteralPath $exe)) { throw "构建产物不存在：$exe" }
}

$outRoot = Join-Path $targetDir 'desktop-bundle'
$stage = Join-Path $outRoot 'CYSJ'
if (Test-Path -LiteralPath $stage) {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $stage | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage 'web\assets') | Out-Null

Copy-Item -LiteralPath $desktopExe -Destination (Join-Path $stage 'dimworld-desktop.exe')
Copy-Item -LiteralPath $cliExe -Destination (Join-Path $stage 'dimworld-cli.exe')
Get-ChildItem -LiteralPath (Join-Path $root 'web') -Filter '*.html' -File |
    Copy-Item -Destination (Join-Path $stage 'web')
Copy-Item -LiteralPath (Join-Path $root 'web\assets\dist') -Destination (Join-Path $stage 'web\assets') -Recurse
Copy-Item -LiteralPath (Join-Path $root 'web\assets\starter-packs') -Destination (Join-Path $stage 'web\assets') -Recurse

Write-Host "桌面运行目录已生成：$stage" -ForegroundColor Green