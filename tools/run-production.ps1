param(
    [string]$RuntimeDir = 'E:\cysj-target-perf\release',
    [string]$Deploy = 'E:\GitHub\CYSJ',
    [string]$DataDir = 'E:\GitHub\CYSJ\data',
    [int]$Port = 8014,
    [string]$Workspace = 'E:\GitHub\CYSJ-source',
    [string]$ApiBase = 'http://127.0.0.1:3425/v1',
    [string]$Model = 'opencode-zen-free/deepseek-v4.1-flash-free',
    [string]$ActorModel = 'opencode-zen-free/deepseek-v4.1-flash-free',
    [string]$MemoryModel = 'opencode-zen-free/mimo-v2.6-flash-free',
    [string]$ComfyBase = 'http://127.0.0.1:8188',
    [string]$ComfyCheckpoint = 'qwen_image_2.1_turbo_int8_convrot.safetensors',
    [string]$ComfyWorkflow = '',
    [string]$ComfyEditWorkflow = ''
)

$ErrorActionPreference = 'Stop'
$exe = Join-Path $RuntimeDir 'dimworld-cli.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "找不到可执行文件: $exe" }
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
if (-not (Test-Path -LiteralPath (Join-Path $Deploy 'web'))) { throw "找不到部署 web 目录" }
if (-not $ComfyWorkflow) { $ComfyWorkflow = Join-Path $Deploy 'comfy-qwen21-t2i.json' }
if (-not $ComfyEditWorkflow) { $ComfyEditWorkflow = Join-Path $Deploy 'comfy-qwen21-edit.json' }

$existing = Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
if ($existing) { throw "端口 $Port 已被 PID $($existing.OwningProcess) 占用；先停止旧进程" }

$logDir = Join-Path $Deploy 'logs'
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$outLog = Join-Path $logDir "prod-$Port-$stamp.out.log"
$errLog = Join-Path $logDir "prod-$Port-$stamp.err.log"

$arguments = @(
    '--host', '127.0.0.1',
    '--port', "$Port",
    '--data-dir', $DataDir,
    '--web-dir', (Join-Path $Deploy 'web'),
    '--agent-workspace', $Workspace,
    '--provider', 'custom',
    '--api-base', $ApiBase,
    '--model', $Model,
    '--memory-model', $MemoryModel,
    '--wi-recursive',
    '--director',
    '--director-mode', 'full',
    '--allow-browser-local',
    '--comfy-base', $ComfyBase,
    '--comfy-checkpoint', $ComfyCheckpoint,
    '--comfy-workflow', $ComfyWorkflow,
    '--comfy-edit-workflow', $ComfyEditWorkflow,
    '--image-mode', 'local',
    '--image-model', 'qwen_image_2.1_turbo'
)

$env:DIMWORLD_ACTOR_MODEL = $ActorModel
$process = Start-Process -FilePath $exe -ArgumentList $arguments -PassThru `
    -RedirectStandardOutput $outLog -RedirectStandardError $errLog -WindowStyle Hidden
Set-Content -LiteralPath (Join-Path $Deploy 'PRODUCTION-PID.txt') -Value $process.Id -Encoding ascii
Write-Host "已启动 PID $($process.Id)，日志: $outLog / $errLog"

$deadline = (Get-Date).AddSeconds(60)
while ((Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 700
    if ($process.HasExited) {
        throw "进程提前退出，退出码 $($process.ExitCode)；查看 $errLog"
    }
    try {
        $raw = & curl.exe -sS --noproxy '*' --max-time 3 "http://127.0.0.1:$Port/api/health" 2>$null
        if ($LASTEXITCODE -eq 0 -and $raw -match '"ok"\s*:\s*true') {
            Write-Host "健康检查通过: http://127.0.0.1:$Port/api/health"
            exit 0
        }
    } catch { }
}
throw "健康检查超时；进程 PID $($process.Id) 仍在运行，请查看 $errLog"
