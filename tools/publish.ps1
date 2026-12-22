param(
    [string]$Source = 'E:\GitHub\CYSJ-source',
    [string]$Deploy = 'E:\GitHub\CYSJ',
    [string]$TargetDir = 'D:\hearth-target',
    [string]$RuntimeDir = 'E:\cysj-target-perf\release',
    [string]$DataDir = 'E:\GitHub\CYSJ\data',
    [int]$Port = 8014,
    [switch]$SkipBuild,
    [switch]$NoRestart,
    [switch]$AllowDirty,
    [int]$KeepBackups = 10,
    [int]$LogDays = 14
)

$ErrorActionPreference = 'Stop'
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$deployLogs = Join-Path $Deploy 'logs'
$backupRoot = Join-Path $Deploy 'backups'
New-Item -ItemType Directory -Force -Path $deployLogs, $backupRoot, $RuntimeDir | Out-Null
$logPath = Join-Path $deployLogs "publish-$stamp.log"
Start-Transcript -Path $logPath -Force | Out-Null

function Get-FreePortOwner([int]$p) {
    $conn = Get-NetTCPConnection -LocalPort $p -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($conn) { return [int]$conn.OwningProcess }
    return 0
}

function Wait-Health([int]$p, [int]$seconds = 45) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        try {
            $raw = & curl.exe -sS --noproxy '*' --max-time 3 "http://127.0.0.1:$p/api/health" 2>$null
            if ($LASTEXITCODE -eq 0 -and $raw -match '"ok"\s*:\s*true') { return $true }
        } catch { }
        Start-Sleep -Milliseconds 700
    }
    return $false
}

function Start-Production {
    $startLog = Join-Path $deployLogs "start-$stamp.out.log"
    $startErr = Join-Path $deployLogs "start-$stamp.err.log"
    $arguments = @(
        '-NoProfile', '-ExecutionPolicy', 'Bypass',
        '-File', (Join-Path $Deploy 'scripts\run-production.ps1'),
        '-RuntimeDir', $RuntimeDir,
        '-Deploy', $Deploy,
        '-DataDir', $DataDir,
        '-Port', "$Port"
    )
    # 不用 -PassThru / -Wait：run-production.ps1 会启动常驻 exe 后退出，
    # 持有子进程句柄会让外层管道一直等；改为只等健康检查，避免部署脚本被挂住。
    Start-Process -FilePath 'powershell.exe' -ArgumentList $arguments `
        -WindowStyle Hidden `
        -RedirectStandardOutput $startLog -RedirectStandardError $startErr
    Start-Sleep -Milliseconds 800
}

function Stop-PortOwner([int]$p) {
    $owner = Get-FreePortOwner $p
    if ($owner -gt 0) {
        Write-Host "停止端口 $p 上的 PID $owner"
        Stop-Process -Id $owner -Force -ErrorAction SilentlyContinue
        for ($i = 0; $i -lt 30; $i++) {
            Start-Sleep -Milliseconds 300
            if ((Get-FreePortOwner $p) -eq 0) { return }
        }
        throw "端口 $p 仍被占用"
    }
}

# 只清理 publish.ps1 自己生成的备份：backups 下的 web-<stamp> 目录、RuntimeDir 下
# <exe>.<stamp>.exe 旧二进制，以及部署/启动日志。backups 里其他手工备份
# （actors-*、data-*、config-* 等）一律不动。
function Remove-OldBackups {
    param([string]$BackupRoot, [string]$RuntimeDir, [string]$LogDir, [int]$KeepWeb = 10, [int]$KeepExe = 10, [int]$LogDays = 14)
    $removed = 0
    $webBackups = @(Get-ChildItem -LiteralPath $BackupRoot -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^web-\d{8}-\d{6}$' } |
        Sort-Object Name -Descending)
    if ($webBackups.Count -gt $KeepWeb) {
        $webBackups | Select-Object -Skip $KeepWeb | ForEach-Object {
            Remove-Item -LiteralPath $_.FullName -Recurse -Force -ErrorAction SilentlyContinue
            $removed++
        }
    }
    foreach ($prefix in @('dimworld-cli', 'dimworld-subagent-worker')) {
        $pattern = "^$([regex]::Escape($prefix))\.\d{8}-\d{6}\.exe$"
        $exeBackups = @(Get-ChildItem -LiteralPath $RuntimeDir -File -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -match $pattern } |
            Sort-Object Name -Descending)
        if ($exeBackups.Count -gt $KeepExe) {
            $exeBackups | Select-Object -Skip $KeepExe | ForEach-Object {
                Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue
                $removed++
            }
        }
    }
    $cutoff = (Get-Date).AddDays(-$LogDays)
    Get-ChildItem -LiteralPath $LogDir -File -ErrorAction SilentlyContinue |
        Where-Object {
            $_.LastWriteTime -lt $cutoff -and
            $_.Name -match '^(publish|start|prod)-.+\.log$' -and
            $_.FullName -ne $script:logPath
        } |
        ForEach-Object {
            Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue
            $removed++
        }
    if ($removed -gt 0) { Write-Host "已清理 $removed 个过期备份/日志（web 保留 $KeepWeb 份、exe 保留 $KeepExe 份、日志保留 $LogDays 天）" }
}

try {
    if (-not (Test-Path (Join-Path $Source '.git'))) { throw "源码目录不是 Git 仓库: $Source" }
    $commit = (& git -C $Source rev-parse HEAD).Trim()
    $subject = (& git -C $Source log -1 --pretty=%s).Trim()
    $dirty = [bool](& git -C $Source status --porcelain)
    if ($dirty -and -not $AllowDirty) { throw "源码有未提交改动；先提交，或用 -AllowDirty 明确允许" }

    # 旧二进制必须在构建前备份：TargetDir 与 RuntimeDir 相同时，构建会直接覆盖生产 exe。
    $oldExe = Join-Path $RuntimeDir 'dimworld-cli.exe'
    $oldExeBackup = Join-Path $RuntimeDir "dimworld-cli.$stamp.exe"
    if (Test-Path $oldExe) {
        Copy-Item -LiteralPath $oldExe -Destination $oldExeBackup -Force
        Write-Host "已备份旧生产二进制: $oldExeBackup"
    }
    $oldWorker = Join-Path $RuntimeDir 'dimworld-subagent-worker.exe'
    $oldWorkerBackup = Join-Path $RuntimeDir "dimworld-subagent-worker.$stamp.exe"
    if (Test-Path $oldWorker) {
        Copy-Item -LiteralPath $oldWorker -Destination $oldWorkerBackup -Force
        Write-Host "已备份旧子代理 worker: $oldWorkerBackup"
    }

    if (-not $SkipBuild) {
        Write-Host "构建 release: $commit"
        & cargo build --release -p dimworld-cli -p dimworld-subagent-worker --target-dir $TargetDir --manifest-path (Join-Path $Source 'Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw "cargo build 失败" }
    }

    $builtExe = Join-Path $TargetDir 'release\dimworld-cli.exe'
    if (-not (Test-Path $builtExe)) { throw "找不到构建产物: $builtExe" }
    $builtWorker = Join-Path $TargetDir 'release\dimworld-subagent-worker.exe'
    if (-not (Test-Path $builtWorker)) { throw "找不到子代理 worker 构建产物: $builtWorker" }
    $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $builtExe).Hash
    $workerSha = (Get-FileHash -Algorithm SHA256 -LiteralPath $builtWorker).Hash
    $bytes = (Get-Item -LiteralPath $builtExe).Length
    $workerBytes = (Get-Item -LiteralPath $builtWorker).Length

    $webSource = Join-Path $Source 'web'
    $webDeploy = Join-Path $Deploy 'web'
    $webBackup = Join-Path $backupRoot "web-$stamp"
    if (Test-Path $webDeploy) { Copy-Item -LiteralPath $webDeploy -Destination $webBackup -Recurse -Force }
    if (-not (Test-Path $webSource)) { throw "找不到源码 web 目录: $webSource" }
    New-Item -ItemType Directory -Force -Path $webDeploy | Out-Null
    & robocopy.exe $webSource $webDeploy /MIR /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "robocopy 同步 web 失败: $LASTEXITCODE" }

    $workflowSource = Join-Path $Source 'deploy\comfy\qwen21-t2i.json'
    if (Test-Path $workflowSource) {
        Copy-Item -LiteralPath $workflowSource -Destination (Join-Path $Deploy 'comfy-qwen21-t2i.json') -Force
    }
    $editWorkflowSource = Join-Path $Source 'deploy\comfy\qwen21-edit.json'
    if (Test-Path $editWorkflowSource) {
        Copy-Item -LiteralPath $editWorkflowSource -Destination (Join-Path $Deploy 'comfy-qwen21-edit.json') -Force
    }

    $scriptSource = Join-Path $Source 'tools'
    $scriptDeploy = Join-Path $Deploy 'scripts'
    New-Item -ItemType Directory -Force -Path $scriptDeploy | Out-Null
    foreach ($name in @('publish.ps1', 'run-production.ps1')) {
        $file = Join-Path $scriptSource $name
        if (Test-Path $file) { Copy-Item -LiteralPath $file -Destination (Join-Path $scriptDeploy $name) -Force }
    }

    $webFiles = Get-ChildItem -LiteralPath $webDeploy -Recurse -File |
        Sort-Object FullName |
        ForEach-Object {
            [pscustomobject]@{
                path = $_.FullName.Substring($webDeploy.Length).TrimStart('\').Replace('\', '/')
                sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash
                bytes = $_.Length
            }
        }
    $webJson = $webFiles | ConvertTo-Json -Compress
    $sha256 = [System.Security.Cryptography.SHA256]::Create()
    $webManifestHash = [BitConverter]::ToString(
        $sha256.ComputeHash([Text.Encoding]::UTF8.GetBytes($webJson))
    ).Replace('-', '')

    $manifestPath = Join-Path $Deploy 'DEPLOY-MANIFEST.json'
    $manifest = [ordered]@{
        schema = 1
        source_repo = $Source
        source_commit = $commit
        source_subject = $subject
        source_dirty = $dirty
        built_at = (Get-Date).ToString('o')
        production_sha256 = $sha
        production_bytes = $bytes
        production_exe = $oldExe
        subagent_worker_sha256 = $workerSha
        subagent_worker_bytes = $workerBytes
        subagent_worker_exe = $oldWorker
        web_files = $webFiles.Count
        web_manifest_sha256 = $webManifestHash
        comfy_base = 'http://127.0.0.1:8188'
        comfy_checkpoint = 'qwen_image_2.1_turbo_int8_convrot.safetensors'
        comfy_workflow = 'comfy-qwen21-t2i.json'
        comfy_edit_workflow = 'comfy-qwen21-edit.json'
        image_mode = 'local'
        image_model = 'qwen_image_2.1_turbo'
        image_backend = 'comfyui-qwen-image-2.1-turbo'
        image_edit_backend = 'comfyui-qwen-image-edit-2511'
        data_dir = $DataDir
        port = $Port
        deployed_at = (Get-Date).ToString('o')
        backups = @(
            $oldExeBackup,
            $oldWorkerBackup,
            $webBackup
        )
    }
    $manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $manifestPath -Encoding utf8

    if (-not $NoRestart) {
        Stop-PortOwner $Port
        $builtFull = [IO.Path]::GetFullPath($builtExe)
        $oldFull = [IO.Path]::GetFullPath($oldExe)
        if ($builtFull -ne $oldFull) {
            Copy-Item -LiteralPath $builtExe -Destination $oldExe -Force
        } else {
            Write-Host "构建产物与生产路径相同（$oldExe），跳过复制"
        }
        if ([IO.Path]::GetFullPath($builtWorker) -ne [IO.Path]::GetFullPath($oldWorker)) {
            Copy-Item -LiteralPath $builtWorker -Destination $oldWorker -Force
        } else {
            Write-Host "worker 构建产物与生产路径相同（$oldWorker），跳过复制"
        }
        Start-Production
        if (-not (Wait-Health $Port 60)) {
            Write-Warning "新版本健康检查失败，回滚"
            Stop-PortOwner $Port
            if (Test-Path $oldExeBackup) { Copy-Item -LiteralPath $oldExeBackup -Destination $oldExe -Force }
            if (Test-Path $oldWorkerBackup) { Copy-Item -LiteralPath $oldWorkerBackup -Destination $oldWorker -Force }
            if (Test-Path $webBackup) {
                & robocopy.exe $webBackup $webDeploy /MIR /NFL /NDL /NJH /NJS /NP | Out-Null
            }
            Start-Production
            throw "部署失败，已回滚到 $oldExeBackup"
        }
    } elseif ((Get-FreePortOwner $Port) -eq 0) {
        if ([IO.Path]::GetFullPath($builtExe) -ne [IO.Path]::GetFullPath($oldExe)) {
            Copy-Item -LiteralPath $builtExe -Destination $oldExe -Force
        }
        if ([IO.Path]::GetFullPath($builtWorker) -ne [IO.Path]::GetFullPath($oldWorker)) {
            Copy-Item -LiteralPath $builtWorker -Destination $oldWorker -Force
        }
    } else {
        Write-Warning "NoRestart 且端口 $Port 仍在运行；保留旧 exe，不替换运行中的文件"
    }

    if (Test-Path (Join-Path $Deploy '.git')) {
        & git -C $Deploy add -A
        & git -C $Deploy commit -m "deploy: $commit $stamp" | Out-Null
    }

    Remove-OldBackups -BackupRoot $backupRoot -RuntimeDir $RuntimeDir -LogDir $deployLogs -KeepWeb $KeepBackups -KeepExe $KeepBackups -LogDays $LogDays

    Write-Host "部署完成 commit=$commit sha256=$sha web=$($webFiles.Count) port=$Port"
    Write-Host "manifest=$manifestPath"
} finally {
    Stop-Transcript | Out-Null
}
