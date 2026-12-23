# 生成 web/assets/dist 下的前端打包资源。
# 用法：powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1
# 优先使用 web/node_modules 里固定版本的 esbuild（npm ci 安装）；未安装时回退 npx 下载固定版本。
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$assets = Join-Path $root 'assets'
$dist = Join-Path $assets 'dist'
$esbuildVersion = '0.25.0'
$localEsbuild = Join-Path $root 'node_modules\.bin\esbuild.cmd'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$chunkDir = Join-Path $dist 'chunks'
if (Test-Path -LiteralPath $chunkDir) {
    try {
        [System.IO.Directory]::Delete($chunkDir, $true)
    } catch {
        # Windows PowerShell 5.1 的 Remove-Item -Recurse 偶发误报目录非空，退化为逐文件清理。
        Get-ChildItem -LiteralPath $chunkDir -Force -File -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $chunkDir -Force -Recurse -ErrorAction SilentlyContinue
    }
}

function Invoke-Esbuild {
    param([string[]]$Arguments)
    if (Test-Path -LiteralPath $localEsbuild) {
        & $localEsbuild @Arguments
    } else {
        & npx --yes "esbuild@$esbuildVersion" @Arguments
    }
    if ($LASTEXITCODE -ne 0) { throw "esbuild failed: $($Arguments -join ' ')" }
}

Set-Location $root

# 入口打包；app 里的后台入口与 Agent 入口都是运行时按 URL 变量动态 import，保留给运行时加载。
Invoke-Esbuild @(
    'assets/app.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/app.bundle.js'
)
# Agent 入口拆成主包 + 懒加载分块：语音、项目值守、团队工作板只在首次点击时加载。
Invoke-Esbuild @(
    'assets/agent.ts', '--bundle', '--splitting', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outdir=assets/dist', '--entry-names=[name].bundle', '--chunk-names=chunks/[name]-[hash]'
)
Invoke-Esbuild @(
    'assets/browser.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/browser.bundle.js'
)
# 后台入口：main.ts + core.ts + shared.ts + sse.ts 打成一个 ESM，
# 页面仍用动态 import 加载，地址与旧 main.js 分开，避免缓存串版本。
Invoke-Esbuild @(
    'assets/backstage/main.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/backstage.js'
)
# 三个必须在页面解析早期执行的极小脚本，也走 TS 源码 + 构建。
Invoke-Esbuild @(
    'assets/viewport.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/viewport.js'
)
# 主题恢复必须在正文之前执行，避免首屏闪回默认主题。
Invoke-Esbuild @(
    'assets/theme-boot.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/theme-boot.js'
)
Invoke-Esbuild @(
    'assets/browser-embed.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/browser-embed.js'
)
Invoke-Esbuild @(
    'assets/backstage-redirect.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/backstage-redirect.js'
)
# 三个必须在页面解析早期执行的极小脚本，也走 TS 源码 + 构建。
# 基础样式必须保持原 HTML 的加载顺序：app -> tokens -> stage -> anime。
$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) "dimworld-web-build-$PID"
New-Item -ItemType Directory -Force -Path $tempDir | Out-Null
$baseCss = Join-Path $tempDir 'base.css'
$agentCss = Join-Path $tempDir 'agent.concat.css'
$order = @('app.css', 'tokens.css', 'stage.css', 'anime.css')
$joined = ($order | ForEach-Object { Get-Content (Join-Path $assets $_) -Raw }) -join "`n"
[IO.File]::WriteAllText($baseCss, $joined, (New-Object Text.UTF8Encoding($false)))
# Agent 样式按需注入在静态样式之后，因此把片场总控台的覆盖样式一起并进 Agent 包，保证后加载仍生效。
$agentJoined = (Get-Content (Join-Path $assets 'agent.css') -Raw) + "`n" + (Get-Content (Join-Path $assets 'studio.css') -Raw)
[IO.File]::WriteAllText($agentCss, $agentJoined, (New-Object Text.UTF8Encoding($false)))
try {
    Invoke-Esbuild @(
        $baseCss, '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/base.bundle.css'
    )
    Invoke-Esbuild @(
        $agentCss, '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/agent.bundle.css'
    )
    Invoke-Esbuild @(
        'assets/studio.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/studio.bundle.css'
    )
    Invoke-Esbuild @(
        'assets/human.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/human.bundle.css'
    )
    Invoke-Esbuild @(
        'assets/themes.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/themes.bundle.css'
    )
    Invoke-Esbuild @(
        'assets/deck.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/deck.bundle.css'
    )
    Invoke-Esbuild @(
        'assets/cel.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/cel.bundle.css'
    )
    Invoke-Esbuild @(
        'assets/browser.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/browser.bundle.css'
    )
    Invoke-Esbuild @(
        'assets/backstage.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/backstage.bundle.css'
    )
}
finally {
    try { if (Test-Path -LiteralPath $tempDir) { [System.IO.Directory]::Delete($tempDir, $true) } } catch {}
}

Add-Type -AssemblyName System.IO.Compression

function Get-GzipBytes {
    param([byte[]]$Bytes)
    $memory = [System.IO.MemoryStream]::new()
    $gzip = [System.IO.Compression.GZipStream]::new($memory, [System.IO.Compression.CompressionMode]::Compress, $true)
    $gzip.Write($Bytes, 0, $Bytes.Length)
    $gzip.Dispose()
    try { return $memory.Length } finally { $memory.Dispose() }
}

$totalRaw = 0L
$totalGzip = 0L
$summary = foreach ($file in Get-ChildItem $dist -Recurse -File | Sort-Object FullName) {
    $bytes = [System.IO.File]::ReadAllBytes($file.FullName)
    $gzipBytes = Get-GzipBytes -Bytes $bytes
    $totalRaw += $bytes.Length
    $totalGzip += $gzipBytes
    [pscustomobject]@{
        Name = $file.FullName.Substring($dist.Length + 1).Replace('\', '/')
        RawKB = [math]::Round($bytes.Length / 1KB, 1)
        GzipKB = [math]::Round($gzipBytes / 1KB, 1)
    }
}
$summary | Format-Table -AutoSize | Out-String | Write-Output
"Total: raw {0:N1} KB, gzip {1:N1} KB" -f ($totalRaw / 1KB), ($totalGzip / 1KB) | Write-Output
