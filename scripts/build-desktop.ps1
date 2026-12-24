# 生成 CYSJ 桌面运行目录；加 -Installer 额外生成 NSIS 安装包。
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-desktop.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-desktop.ps1 -Release -Installer
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-desktop.ps1 -SkipBundles
#
# 运行目录默认在 target/desktop-bundle/CYSJ/：
#   dimworld-desktop.exe  桌面壳
#   dimworld-cli.exe      本地后端
#   web/                  已构建的前端页面与 dist 资源
param(
    [switch]$Release,
    [switch]$SkipBundles,
    [switch]$Installer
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

$targetDir = [IO.Path]::GetFullPath($(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }))
$profile = if ($Release) { 'release' } else { 'debug' }

if ($Release) {
    cargo build -p dimworld-cli --release --target-dir $targetDir
} else {
    cargo build -p dimworld-cli --target-dir $targetDir
}
if ($LASTEXITCODE -ne 0) { throw 'cargo build dimworld-cli failed' }

if ($Release) {
    cargo build --manifest-path (Join-Path $root 'src-tauri\Cargo.toml') --release --target-dir $targetDir
} else {
    cargo build --manifest-path (Join-Path $root 'src-tauri\Cargo.toml') --target-dir $targetDir
}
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

if ($Installer) {
    # `tauri.conf.json` 的 bundle.resources 引用了 CLI 与 web 资源；先把 CLI
    # 放进打包输入目录，再由 Tauri 3 CLI 生成 NSIS 安装包。
    $bundleInput = Join-Path $root 'src-tauri\binaries'
    New-Item -ItemType Directory -Force -Path $bundleInput | Out-Null
    Copy-Item -LiteralPath $cliExe -Destination (Join-Path $bundleInput 'dimworld-cli.exe') -Force

    $oldTargetDir = $env:CARGO_TARGET_DIR
    $env:CARGO_TARGET_DIR = $targetDir
    try {
        if ($Release) {
            & npx -y '@tauri-apps/cli@3.0.0-alpha.7' build --ci --ignore-version-mismatches --no-sign -- --offline
        } else {
            & npx -y '@tauri-apps/cli@3.0.0-alpha.7' build --debug --ci --ignore-version-mismatches --no-sign -- --offline
        }
        if ($LASTEXITCODE -ne 0) { throw 'tauri build failed' }
    } finally {
        if ($null -eq $oldTargetDir) {
            Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
        } else {
            $env:CARGO_TARGET_DIR = $oldTargetDir
        }
    }

    $bundleDir = Join-Path $binDir 'bundle'
    $nsis = Get-ChildItem -LiteralPath (Join-Path $bundleDir 'nsis') -Filter '*-setup.exe' -File -ErrorAction SilentlyContinue
    if (-not $nsis) { throw "未找到 NSIS 安装包：$bundleDir\nsis" }
    Write-Host "NSIS 安装包：$($nsis[0].FullName)" -ForegroundColor Green
}