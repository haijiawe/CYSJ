# 把 8 个开局世界扩展成开荒 / 中期 / 后期三个阶段剧团。
# 前置：先运行 tools/import-starter-packs.ps1，确保世界、角色、演员和开荒剧团已经存在。
# 用法：
#   pwsh -File tools/import-stage-packs.ps1
#   pwsh -File tools/import-stage-packs.ps1 -Force   # 更新本脚本管理的阶段剧团，不覆盖聊天
[CmdletBinding()]
param(
    [string]$BaseUrl = "http://127.0.0.1:18000",
    [string]$PacksDir = (Join-Path $PSScriptRoot "..\content\starter-packs"),
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$BaseUrl = $BaseUrl.TrimEnd("/")
$PacksDir = (Resolve-Path -LiteralPath $PacksDir).Path

function Invoke-Troupe {
    param(
        [Parameter(Mandatory = $true)][string]$Method,
        [Parameter(Mandatory = $true)][string]$Path,
        [object]$Body = $null
    )

    $params = @{
        Method      = $Method
        Uri         = "$BaseUrl$Path"
        ErrorAction = "Stop"
        TimeoutSec  = 90
    }
    if ($null -ne $Body) {
        $json = $Body | ConvertTo-Json -Depth 40 -Compress
        $params.ContentType = "application/json; charset=utf-8"
        $params.Body = [Text.Encoding]::UTF8.GetBytes($json)
    }
    Invoke-RestMethod @params
}

function Get-Maybe {
    param([Parameter(Mandatory = $true)][string]$Path)
    try {
        Invoke-Troupe -Method "GET" -Path $Path
    }
    catch {
        $response = $_.Exception.Response
        if ($null -ne $response -and [int]$response.StatusCode -eq 404) {
            return $null
        }
        throw
    }
}

function Encode-PathPart {
    param([Parameter(Mandatory = $true)][string]$Value)
    [uri]::EscapeDataString($Value)
}

function Get-Groups {
    $groups = Invoke-Troupe -Method "GET" -Path "/api/groups"
    # PowerShell 有时会把整个 JSON 数组当成一个对象返回，先拆一层。
    if ($groups -is [System.Array] -and $groups.Count -eq 1 -and $groups[0] -is [System.Array]) {
        $groups = $groups[0]
    }
    return @($groups)
}

function Find-GroupByName {
    param([Parameter(Mandatory = $true)][string]$Name)
    $groups = Get-Groups
    return @($groups) | Where-Object { $_.name -eq $Name } | Select-Object -First 1
}

function Copy-Group {
    param([Parameter(Mandatory = $true)]$Group)
    $copy = [ordered]@{}
    foreach ($property in $Group.PSObject.Properties) {
        $copy[$property.Name] = $property.Value
    }
    return $copy
}

function Get-CharacterId {
    param([Parameter(Mandatory = $true)][string]$Name)
    $character = Get-Maybe -Path "/api/characters/$(Encode-PathPart $Name)"
    if ($null -eq $character -or [string]::IsNullOrWhiteSpace($character.id)) {
        throw "角色「$Name」不存在，请先运行 import-starter-packs.ps1。"
    }
    return $character.id
}

function Get-MemberOrder {
    param(
        [Parameter(Mandatory = $true)]$Pack,
        [Parameter(Mandatory = $true)][string]$SpeakerName
    )
    $speaker = $Pack.characters | Where-Object { $_.name -eq $SpeakerName } | Select-Object -First 1
    if ($null -eq $speaker) {
        throw "$($Pack.title)：阶段开场发言者「$SpeakerName」不在角色表中。"
    }
    $ids = @()
    $ids += Get-CharacterId -Name $SpeakerName
    foreach ($character in $Pack.characters) {
        if ($character.name -ne $SpeakerName) {
            $ids += Get-CharacterId -Name $character.name
        }
    }
    return $ids
}

function Set-WorldStageEntries {
    param([Parameter(Mandatory = $true)][string]$WorldName)

    $world = Get-Maybe -Path "/api/worlds/$(Encode-PathPart $WorldName)"
    if ($null -eq $world -or $null -eq $world.entries) {
        throw "世界书「$WorldName」不存在，请先运行 import-starter-packs.ps1。"
    }

    $entries = [ordered]@{}
    foreach ($property in $world.entries.PSObject.Properties) {
        $entries[$property.Name] = $property.Value
    }
    $comments = @($entries.Values | ForEach-Object { $_.comment })

    $stageEntries = @(
        [ordered]@{
            uid      = 6
            key      = @("开荒")
            comment  = "阶段·开荒"
            content  = "当前是开荒期：玩家刚进入这个世界，能力、关系和信息都最少。冲突只处理眼前局部目标；NPC 只给下一步，不主动揭示终局真相；不要让后期人物、组织或答案提前登场。"
            constant = $false
        },
        [ordered]@{
            uid      = 7
            key      = @("中期")
            comment  = "阶段·中期"
            content  = "当前是中期：玩家已经完成第一次入门任务，有基本身份和至少一个盟友。冲突从个人扩大到组织、关系或地域；允许揭开一层真相，但每次揭示都要付出代价；关键角色开始要求玩家选边。"
            constant = $false
        },
        [ordered]@{
            uid      = 8
            key      = @("后期")
            comment  = "阶段·后期"
            content  = "当前是后期：终局条件已经出现，之前隐瞒可以追问；不再新增旁支；玩家的选择决定谁留下、谁离开、什么被公开。此阶段可以让角色说出真话，但真话必须改变局面。"
            constant = $false
        }
    )

    $changed = $false
    foreach ($entry in $stageEntries) {
        if ($comments -notcontains $entry.comment) {
            $entries["$($entries.Count)"] = $entry
            $changed = $true
        }
    }
    if (-not $changed) {
        return "existing"
    }
    Invoke-Troupe -Method "PUT" -Path "/api/worlds/$(Encode-PathPart $WorldName)" -Body @{ entries = $entries } | Out-Null
    return "updated"
}

function Get-ScenarioText {
    param(
        [Parameter(Mandatory = $true)]$Scene,
        [Parameter(Mandatory = $true)][string]$Stage
    )
    $roles = @($Scene.player_roles | ForEach-Object { $_.name }) -join " / "
    $hook = ([string]$Scene.hook).TrimEnd([char]0x3002)
    $pressure = ([string]$Scene.pressure).TrimEnd([char]0x3002)
    $approachLines = @($Scene.approaches | ForEach-Object { "· $_" }) -join "`n"
    $complicationLines = @($Scene.complications | ForEach-Object { "· $_" }) -join "`n"
    return @"
{0}。{1}。{2}。{3}。当前阶段：{4}。
{5}

场景空间与感官：{6}
可行做法：
{7}
可能变数（每场最多用一条）：
{8}
本场隐藏事实（不主动说出，只在玩家验证时承认）：{9}
失败向前：{10}
导演层：势力时钟只在玩家拖延、失败或回避时推进一格；随机预兆每场最多一条，不解释来源。
玩家可扮演：{11}。
"@ -f $Scene.time, $Scene.place, $Scene.weather, $hook, $Stage, $pressure, $Scene.grounding, $approachLines, $complicationLines, $Scene.hidden_fact, $Scene.fail_forward, $roles
}

function Save-StageGroup {
    param(
        [Parameter(Mandatory = $true)]$Pack,
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)]$Scene,
        [Parameter(Mandatory = $true)][string]$Stage,
        [Parameter(Mandatory = $true)][int]$StageOrder,
        [Parameter(Mandatory = $true)][string]$SpeakerName,
        [object]$Existing = $null
    )

    $memberIds = Get-MemberOrder -Pack $Pack -SpeakerName $SpeakerName
    $speakerId = $memberIds[0]
    $memberConfig = [ordered]@{}
    foreach ($id in $memberIds) {
        $memberConfig[$id] = [ordered]@{
            weight   = if ($id -eq $speakerId) { 3 } else { 2 }
            cooldown = if ($id -eq $speakerId) { 0 } else { 1 }
        }
    }

    $existingChats = @()
    if ($null -ne $Existing -and $null -ne $Existing.chats) {
        $existingChats = @($Existing.chats)
    }
    $sceneName = if ($null -ne $Scene.PSObject.Properties["name"]) { $Scene.name } else { $Scene.scene_name }

    $group = [ordered]@{
        id                            = if ($null -ne $Existing) { $Existing.id } else { "" }
        name                          = $Name
        members                       = [string[]]$memberIds
        avatar                        = if ($null -ne $Existing) { $Existing.avatar } else { $null }
        speaker_strategy              = "smart"
        member_config                 = $memberConfig
        disabled_members              = [string[]]@()
        allow_self_responses          = $false
        auto_mode_delay_ms            = 0
        generation_mode               = "append"
        generation_mode_join_prefix   = "{{char}}："
        generation_mode_join_suffix   = "（END）"
        fav                           = $true
        hide_muted_sprites            = $true
        chat_id                       = if ($null -ne $Existing) { $Existing.chat_id } else { $null }
        chats                         = [string[]]$existingChats
        world_id                      = $Pack.world.name
        scene_name                    = $sceneName
        scenario                      = (Get-ScenarioText -Scene $Scene -Stage $Stage)
        metadata                      = [ordered]@{
            starter_pack = $true
            stage        = $Stage
            stage_order  = $StageOrder
            base_slug    = $Pack.slug
            base_title   = $Pack.title
            genre        = $Pack.genre
            one_liner    = $Pack.one_liner
            order        = [int]$Pack.order
        }
    }

    if ($null -ne $Existing) {
        return Invoke-Troupe -Method "PUT" -Path "/api/groups/$(Encode-PathPart $Existing.id)" -Body $group
    }
    return Invoke-Troupe -Method "POST" -Path "/api/groups" -Body $group
}

function Ensure-GroupChat {
    param(
        [Parameter(Mandatory = $true)]$Group,
        [Parameter(Mandatory = $true)][string]$Opening,
        [Parameter(Mandatory = $true)][string]$SpeakerId
    )

    $encodedGroup = Encode-PathPart $Group.id
    $chats = Invoke-Troupe -Method "GET" -Path "/api/groups/$encodedGroup/chats"
    if ($chats -is [System.Array] -and $chats.Count -eq 1 -and $chats[0] -is [System.Array]) {
        $chats = $chats[0]
    }
    if (@($chats) -contains "default") {
        return "existing"
    }

    $body = [ordered]@{
        chat_id    = "default"
        greeting   = $Opening
        speaker_id = $SpeakerId
    }
    Invoke-Troupe -Method "POST" -Path "/api/groups/$encodedGroup/chats" -Body $body | Out-Null
    $updated = Copy-Group -Group $Group
    $updated.chat_id = "default"
    $updated.chats = [string[]]@("default")
    Invoke-Troupe -Method "PUT" -Path "/api/groups/$encodedGroup" -Body $updated | Out-Null
    return "created"
}

function Get-OrCreateStageGroup {
    param(
        [Parameter(Mandatory = $true)]$Pack,
        [Parameter(Mandatory = $true)][string]$Name,
        [Parameter(Mandatory = $true)]$Scene,
        [Parameter(Mandatory = $true)][string]$Stage,
        [Parameter(Mandatory = $true)][int]$StageOrder,
        [Parameter(Mandatory = $true)][string]$SpeakerName
    )

    $existing = Find-GroupByName -Name $Name
    if ($null -ne $existing -and -not $Force -and $null -ne $existing.metadata -and $existing.metadata.stage -eq $Stage) {
        return @{ Group = $existing; State = "existing" }
    }
    $saved = Save-StageGroup -Pack $Pack -Name $Name -Scene $Scene -Stage $Stage -StageOrder $StageOrder -SpeakerName $SpeakerName -Existing $existing
    return @{ Group = $saved; State = if ($null -ne $existing) { "updated" } else { "created" } }
}

$packs = Get-ChildItem -LiteralPath $PacksDir -Filter "*.json" |
    Where-Object { $_.Name -match '^\d{2}-' } |
    Sort-Object Name |
    ForEach-Object { Get-Content -Raw -Encoding utf8 $_.FullName | ConvertFrom-Json }

$stagesFile = Join-Path $PacksDir "stages.json"
if (-not (Test-Path -LiteralPath $stagesFile)) {
    throw "没有找到阶段配置：$stagesFile"
}
$stageConfig = Get-Content -Raw -Encoding utf8 $stagesFile | ConvertFrom-Json
$stages = @($stageConfig.stages)

$packBySlug = @{}
foreach ($pack in $packs) { $packBySlug[$pack.slug] = $pack }

$report = @()
foreach ($pack in $packs) {
    $worldState = Set-WorldStageEntries -WorldName $pack.world.name
    $baseScene = $pack.scene
    $earlyName = $pack.title -replace "：", "·开荒："

    # 把原来的默认剧团改名为“开荒”，保留它的聊天和 chat_id。
    $earlyExisting = Find-GroupByName -Name $earlyName
    if ($null -eq $earlyExisting) {
        $earlyExisting = Find-GroupByName -Name $pack.title
    }
    $earlySaved = Save-StageGroup -Pack $pack -Name $earlyName -Scene $baseScene -Stage "开荒" -StageOrder 1 -SpeakerName $baseScene.opening_speaker -Existing $earlyExisting
    $earlySpeakerId = (Get-MemberOrder -Pack $pack -SpeakerName $baseScene.opening_speaker)[0]
    $earlyChat = Ensure-GroupChat -Group $earlySaved -Opening $baseScene.opening -SpeakerId $earlySpeakerId

    $stageReports = @()
    foreach ($stage in @($stages | Where-Object { $_.base_slug -eq $pack.slug } | Sort-Object stage_order)) {
        $result = Get-OrCreateStageGroup -Pack $pack -Name $stage.group_name -Scene $stage -Stage $stage.stage -StageOrder ([int]$stage.stage_order) -SpeakerName $stage.opening_speaker
        $speakerId = (Get-MemberOrder -Pack $pack -SpeakerName $stage.opening_speaker)[0]
        $chatState = Ensure-GroupChat -Group $result.Group -Opening $stage.opening -SpeakerId $speakerId
        $stageReports += [ordered]@{
            stage   = $stage.stage
            group   = $result.Group.name
            state   = $result.State
            chat    = $chatState
            scene   = $stage.scene_name
            speaker = $stage.opening_speaker
        }
    }

    $report += [ordered]@{
        base       = $pack.title
        world      = $pack.world.name
        world_book = $worldState
        early      = [ordered]@{
            group = $earlySaved.name
            chat  = $earlyChat
            scene = $baseScene.name
            speaker = $baseScene.opening_speaker
        }
        stages     = $stageReports
    }
}

$reportPath = Join-Path (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "..")).Path "target\stage-import-report.json"
$report | ConvertTo-Json -Depth 20 | Set-Content -LiteralPath $reportPath -Encoding utf8
$report | ForEach-Object {
    [pscustomobject]@{
        base  = $_.base
        early = $_.early.group
        mid   = (@($_.stages | Where-Object { $_.stage -eq "中期" })[0]).group
        late  = (@($_.stages | Where-Object { $_.stage -eq "后期" })[0]).group
    }
} | Format-Table -AutoSize
