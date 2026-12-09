# 生成 web/assets/dist 下的前端打包资源。
# 用法：powershell -ExecutionPolicy Bypass -File web/build-bundles.ps1
# 需要 Node.js 与 npx；首次运行会下载固定版本的 esbuild。
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$assets = Join-Path $root 'assets'
$dist = Join-Path $assets 'dist'
$esbuildVersion = '0.25.0'
New-Item -ItemType Directory -Force -Path $dist | Out-Null

function Invoke-Esbuild {
    param([string[]]$Arguments)
    & npx --yes "esbuild@$esbuildVersion" @Arguments
    if ($LASTEXITCODE -ne 0) { throw "esbuild failed: $($Arguments -join ' ')" }
}

Set-Location $root

# 入口打包；两个动态入口保持 external，路径相对 dist 仍然成立。
Invoke-Esbuild @(
    'assets/app.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--external:../backstage/main.js*', '--external:../agent.js',
    '--outfile=assets/dist/app.bundle.js'
)
Invoke-Esbuild @(
    'assets/agent.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/agent.bundle.js'
)
Invoke-Esbuild @(
    'assets/browser.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/browser.bundle.js'
)
# 后台旧页仍是直载 JS，用构建后的共享模块承接 shared/sse。
Invoke-Esbuild @(
    'assets/shared.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/shared.js'
)
Invoke-Esbuild @(
    'assets/sse.ts', '--bundle', '--format=esm', '--minify', '--target=es2020',
    '--charset=utf8', '--legal-comments=none',
    '--outfile=assets/dist/sse.js'
)

# 基础样式必须保持原 HTML 的加载顺序：app -> tokens -> stage -> anime。
$baseCss = Join-Path $dist 'base.css'
$order = @('app.css', 'tokens.css', 'stage.css', 'anime.css')
$joined = ($order | ForEach-Object { Get-Content (Join-Path $assets $_) -Raw }) -join "`n"
[IO.File]::WriteAllText($baseCss, $joined, (New-Object Text.UTF8Encoding($false)))
try {
    Invoke-Esbuild @(
        'assets/dist/base.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/base.bundle.css'
    )
    Invoke-Esbuild @(
        'assets/agent.css', '--minify', '--charset=utf8', '--legal-comments=none',
        '--outfile=assets/dist/agent.bundle.css'
    )
}
finally {
    Remove-Item -LiteralPath $baseCss -Force -ErrorAction SilentlyContinue
}

Get-ChildItem $dist -File | Sort-Object Name | Select-Object Name, Length
