# 本地门禁：把 .github/workflows/ci.yml 里的检查在推之前跑一遍。
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1 -Fast   # 只跑 Rust
#
# CI 覆盖更全（cargo-deny、两个 OS、browser smoke），这里只求"推之前别红"。
param(
    [switch]$Fast,          # 跳过前端与打包
    [switch]$SkipBundle     # 跑前端检查但不重建 bundle
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$script:failed = @()
function Step([string]$name, [scriptblock]$body) {
    Write-Host ""
    Write-Host "== $name" -ForegroundColor Cyan
    $sw = [Diagnostics.Stopwatch]::StartNew()
    & $body
    if ($LASTEXITCODE -ne 0) {
        $script:failed += $name
        Write-Host "   FAIL ($($sw.Elapsed.TotalSeconds.ToString('0.0'))s)" -ForegroundColor Red
        return
    }
    Write-Host "   ok ($($sw.Elapsed.TotalSeconds.ToString('0.0'))s)" -ForegroundColor Green
}

Step 'cargo fmt --check' { cargo fmt --all -- --check }
Step 'cargo check' { cargo check --workspace --all-targets }
Step 'cargo clippy' { cargo clippy --workspace --all-targets -- -D warnings }
Step 'desktop fmt --check' { cargo fmt --manifest-path src-tauri/Cargo.toml -- --check }
Step 'desktop check' { cargo check --manifest-path src-tauri/Cargo.toml --all-targets }
Step 'desktop clippy' { cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings }
Step 'check-architecture' { node tools/check-architecture.mjs }
Step 'cargo test' { cargo test --workspace }

if (-not $Fast) {
    Step 'tsc' {
        Push-Location web
        try { npx -p typescript@7.1.2 tsc -p tsconfig.json } finally { Pop-Location }
    }
    Step 'check-esm' { node --experimental-vm-modules tools/check-esm.mjs }
    Step 'check-boundary' { node tools/check-boundary.mjs }
    Step 'check-openapi-routes' { node tools/check-openapi-routes.mjs }
    Step 'check-unsafe-comments' { node tools/check-unsafe-comments.mjs }
    Step 'check-css-colors' { node tools/check-css-colors.mjs }
    Step 'frontend tests' {
        node tests/sse.test.mjs
        if ($LASTEXITCODE -ne 0) { return }
        node tests/agent-media.test.mjs
        if ($LASTEXITCODE -ne 0) { return }
        node tests/agent-history-label.test.mjs
        if ($LASTEXITCODE -ne 0) { return }
        node tests/html-escape.test.mjs
        if ($LASTEXITCODE -ne 0) { return }
        node tests/text-expressions.test.mjs
    }
    if (-not $SkipBundle) {
        Step 'build bundles' {
            Push-Location web
            try { powershell -NoProfile -ExecutionPolicy Bypass -File build-bundles.ps1 } finally { Pop-Location }
        }
    }
}

Write-Host ""
if ($script:failed.Count -gt 0) {
    Write-Host ("门禁未通过：" + ($script:failed -join '、')) -ForegroundColor Red
    exit 1
}
Write-Host '门禁通过' -ForegroundColor Green