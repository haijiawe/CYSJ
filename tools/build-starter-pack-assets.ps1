# 从 content/starter-packs 生成前端按需加载的示例世界静态资源。
# 输出：web/assets/starter-packs/<order>-<slug>.json 与 index.json
# 源文件保持不动；中途在临时目录运行 apply-enrichment.ps1 合并设定补充层。
[CmdletBinding()]
param(
    [string]$PacksDir = (Join-Path $PSScriptRoot "..\content\starter-packs"),
    [string]$OutDir = (Join-Path $PSScriptRoot "..\web\assets\starter-packs")
)

$ErrorActionPreference = "Stop"
$PacksDir = (Resolve-Path -LiteralPath $PacksDir).Path
$OutDir = [IO.Path]::GetFullPath($OutDir)

$bibles = Get-Content -Raw -Encoding utf8 (Join-Path $PacksDir "world-bibles.json") | ConvertFrom-Json
$slugs = @($bibles.worlds | ForEach-Object { $_.slug })
if ($slugs.Count -eq 0) { throw "world-bibles.json 里没有世界。" }

$temp = Join-Path ([IO.Path]::GetTempPath()) ("cysj-starter-assets-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $temp -Force | Out-Null
try {
    foreach ($name in @("world-bibles.json", "character-bibles.json", "scene-grounding.json", "director-decks.json", "stages.json")) {
        Copy-Item -LiteralPath (Join-Path $PacksDir $name) -Destination (Join-Path $temp $name)
    }
    foreach ($slug in $slugs) {
        $pack = Get-ChildItem -LiteralPath $PacksDir -Filter "*-$slug.json" | Select-Object -First 1
        if ($null -eq $pack) { throw "缺少示例世界源文件：$slug" }
        Copy-Item -LiteralPath $pack.FullName -Destination (Join-Path $temp $pack.Name)
    }

    & pwsh -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "apply-enrichment.ps1") -PacksDir $temp | Out-Host

    $index = @()
    foreach ($file in (Get-ChildItem -LiteralPath $temp -Filter "0*.json" | Sort-Object Name)) {
        $pack = Get-Content -Raw -Encoding utf8 $file.FullName | ConvertFrom-Json
        $meta = [ordered]@{
            order           = [int]$pack.order
            slug            = $pack.slug
            title           = $pack.title
            genre           = $pack.genre
            one_liner       = $pack.one_liner
            player_fantasy  = $pack.player_fantasy
            tone            = $pack.tone
            scene           = [ordered]@{
                name  = $pack.scene.name
                place = $pack.scene.place
                time  = $pack.scene.time
                hook  = $pack.scene.hook
            }
            cast            = @($pack.characters | ForEach-Object { [ordered]@{ name = $_.name; tagline = $_.tagline } })
            entry_count     = @($pack.world.entries).Count
            character_count = @($pack.characters).Count
            file            = $file.Name
        }
        $index += $meta
    }

    New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
    Get-ChildItem -LiteralPath $OutDir -Filter "*.json" | Remove-Item -Force
    foreach ($file in (Get-ChildItem -LiteralPath $temp -Filter "0*.json" | Sort-Object Name)) {
        Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $OutDir $file.Name)
    }
    $indexJson = $index | ConvertTo-Json -Depth 10
    Set-Content -LiteralPath (Join-Path $OutDir "index.json") -Value $indexJson -Encoding utf8
    Write-Host "已生成 $($index.Count) 个示例世界到 $OutDir"
}
finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Recurse -Force }
}