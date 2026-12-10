# 导入 Troupe 开局包：世界书、角色卡、演员档案、三人剧团、开场会话。
# 用法：
#   pwsh -File tools/import-starter-packs.ps1
#   pwsh -File tools/import-starter-packs.ps1 -Force   # 覆盖同名的本脚本内容（不会覆盖已有聊天）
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
        Method     = $Method
        Uri        = "$BaseUrl$Path"
        ErrorAction = "Stop"
        TimeoutSec = 90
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

function New-CharacterCard {
    param(
        [Parameter(Mandatory = $true)]$Pack,
        [Parameter(Mandatory = $true)]$Character
    )

    [ordered]@{
        id                         = ""
        name                       = $Character.name
        description                = $Character.description
        personality                = $Character.personality
        scenario                   = $Character.scenario
        first_mes                  = $Character.first_mes
        mes_example                = $Character.mes_example
        creator_notes              = ("Troupe 开局 {0:00}｜{1}｜{2}" -f [int]$Pack.order, $Pack.title, $Character.tagline)
        system_prompt              = ""
        post_history_instructions  = ""
        alternate_greetings        = @($Character.alternate_greetings)
        group_only_greetings       = @($Character.group_only_greetings)
        tags                       = @($Character.tags)
        creator                    = "Troupe"
        character_version          = "1.0"
        extensions                 = @{}
    }
}

function Ensure-Character {
    param(
        [Parameter(Mandatory = $true)]$Pack,
        [Parameter(Mandatory = $true)]$Character
    )

    $id = $Character.name
    $path = "/api/characters/$(Encode-PathPart $id)"
    $existing = Get-Maybe -Path $path
    if ($null -ne $existing -and -not $Force) {
        if ($existing.creator_notes -notlike "Troupe 开局*") {
            throw "角色「$id」已存在且不是开局包内容，停止导入。"
        }
        return $existing
    }

    $card = New-CharacterCard -Pack $Pack -Character $Character
    if ($null -ne $existing) {
        $card.id = $existing.id
        return Invoke-Troupe -Method "PUT" -Path $path -Body $card
    }
    Invoke-Troupe -Method "POST" -Path "/api/characters" -Body $card
}

function Ensure-World {
    param([Parameter(Mandatory = $true)]$Pack)

    $name = $Pack.world.name
    $path = "/api/worlds/$(Encode-PathPart $name)"
    $existing = Get-Maybe -Path $path
    # 世界书接口对不存在的名字会返回 {"entries":{}}，不能把空书当成已存在。
    $existingProperties = @()
    if ($null -ne $existing -and $null -ne $existing.entries) {
        $existingProperties = @($existing.entries.PSObject.Properties)
    }
    $existingCount = $existingProperties.Count

    # 合并而不是重建：保留阶段规则和其他手工条目，只按 comment 更新本包条目。
    $merged = [ordered]@{}
    $nextUid = 0
    foreach ($property in $existingProperties) {
        $entry = $property.Value
        $merged[$property.Name] = $entry
        if ($null -ne $entry.uid -and [int]$entry.uid -ge $nextUid) {
            $nextUid = [int]$entry.uid + 1
        }
    }

    $index = 0
    foreach ($entry in $Pack.world.entries) {
        $old = @($merged.Values) | Where-Object { $_.comment -eq $entry.comment } | Select-Object -First 1
        if ($null -ne $old) {
            $uid = $old.uid
            $order = $old.order
        }
        else {
            $uid = $nextUid
            $nextUid++
            $order = (100 - ($index * 10))
        }

        $merged["$uid"] = [ordered]@{
            uid                         = $uid
            key                         = @($entry.keys)
            keysecondary                = @()
            comment                     = $entry.comment
            content                     = $entry.content
            constant                    = [bool]$entry.constant
            vectorized                  = $false
            selective                   = $true
            selectiveLogic              = 0
            addMemo                     = $true
            order                       = $order
            position                    = 0
            disable                     = $false
            excludeRecursion            = $false
            preventRecursion            = $false
            delayUntilRecursion         = $false
            matchPersonaDescription     = $false
            matchCharacterDescription   = $false
            matchCharacterPersonality   = $false
            matchCharacterDepthPrompt   = $false
            matchScenario               = $false
            matchCreatorNotes           = $false
            probability                 = if ($null -ne $entry.probability) { [int]$entry.probability } else { 100 }
            useProbability              = if ($null -ne $entry.useProbability) { [bool]$entry.useProbability } else { $true }
            depth                       = 4
            group                       = ""
            groupOverride               = $false
            groupWeight                 = 100
            scanDepth                   = $null
            ignoreBudget                = $false
            caseSensitive               = $null
        }
        $index++
    }

    $body = @{ entries = $merged }
    if ($existingCount -gt 0) {
        $saved = Invoke-Troupe -Method "PUT" -Path $path -Body $body
    }
    else {
        $saved = Invoke-Troupe -Method "POST" -Path $path -Body $body
    }
    if ($null -ne $saved.name) { return $saved.name }
    return $name
}

function Ensure-Actor {
    param(
        [Parameter(Mandatory = $true)]$Pack,
        [Parameter(Mandatory = $true)]$Character,
        [Parameter(Mandatory = $true)][string]$CharacterId,
        [Parameter(Mandatory = $true)][string]$WorldName
    )

    $body = [ordered]@{
        id            = $CharacterId
        kind          = "character"
        display_name  = $Character.name
        world_id      = $WorldName
        faction       = $Pack.title
        auto_speak    = $true
        memory_policy = [ordered]@{
            allow_global        = $false
            allow_character     = $true
            allow_group_shared  = $false
            allow_group_private = $true
            auto_extract        = $false
        }
    }
    Invoke-Troupe -Method "PUT" -Path "/api/actors/$(Encode-PathPart $CharacterId)" -Body $body
}

function Find-GroupByName {
    param([Parameter(Mandatory = $true)][string]$Name)
    # Invoke-RestMethod 在函数里可能把整个 JSON 数组当成一个对象返回，先拆一层。
    $groups = Invoke-Troupe -Method "GET" -Path "/api/groups"
    if ($groups -is [System.Array] -and $groups.Count -eq 1 -and $groups[0] -is [System.Array]) {
        $groups = $groups[0]
    }
    $match = @($groups) | Where-Object { $_.name -eq $Name } | Select-Object -First 1
    return $match
}

function Find-StarterGroup {
    param(
        [Parameter(Mandatory = $true)][string]$Slug,
        [Parameter(Mandatory = $true)][string]$Title
    )
    # 先找同名；再找同一包的“开荒”剧团，兼容之前改过标题的剧团，避免重名新建。
    $groups = Invoke-Troupe -Method "GET" -Path "/api/groups"
    if ($groups -is [System.Array] -and $groups.Count -eq 1 -and $groups[0] -is [System.Array]) {
        $groups = $groups[0]
    }
    $all = @($groups)
    $exact = $all | Where-Object { $_.name -eq $Title } | Select-Object -First 1
    if ($null -ne $exact) { return $exact }
    return $all |
        Where-Object {
            $_.metadata -and
            $_.metadata.starter_pack -eq $true -and
            (($_.metadata.pack_slug -eq $Slug) -or ($_.metadata.base_slug -eq $Slug)) -and
            ($null -eq $_.metadata.stage -or $_.metadata.stage -eq "开荒")
        } |
        Select-Object -First 1
}

function Ensure-Group {
    param(
        [Parameter(Mandatory = $true)]$Pack,
        [Parameter(Mandatory = $true)][string]$WorldName,
        [Parameter(Mandatory = $true)][string]$SpeakerId,
        [Parameter(Mandatory = $true)][string[]]$MemberIds
    )

    $existing = Find-StarterGroup -Slug $Pack.slug -Title $Pack.title
    if ($null -ne $existing -and -not $Force) {
        if ($null -eq $existing.metadata -or $existing.metadata.starter_pack -ne $true) {
            throw "群聊「$($Pack.title)」已存在且不是开局包内容，停止导入。"
        }
        # 标题或成员可能变了，继续走更新；已有聊天会保留。
    }

    $memberConfig = [ordered]@{}
    foreach ($id in $MemberIds) {
        $memberConfig[$id] = [ordered]@{
            weight   = if ($id -eq $SpeakerId) { 3 } else { 2 }
            cooldown = if ($id -eq $SpeakerId) { 0 } else { 1 }
        }
    }

    $roles = @($Pack.scene.player_roles | ForEach-Object { $_.name }) -join " / "
    $approachLines = @($Pack.scene.approaches | ForEach-Object { "· $_" }) -join "`n"
    $complicationLines = @($Pack.scene.complications | ForEach-Object { "· $_" }) -join "`n"
    $scenarioText = @"
当前阶段：开荒。
{0}。{1}。{2}。
{3}

{4}

场景空间与感官：{5}
可行做法：
{6}
可能变数（每场最多用一条）：
{7}
本场隐藏事实（不主动说出，只在玩家验证时承认）：{8}
失败向前：{9}
导演层：势力时钟只在玩家拖延、失败或回避时推进一格；随机预兆每场最多一条，不解释来源。
玩家可扮演：{10}。
"@ -f $Pack.scene.time, $Pack.scene.place, $Pack.scene.weather, $Pack.scene.hook, $Pack.scene.pressure, $Pack.scene.grounding, $approachLines, $complicationLines, $Pack.scene.hidden_fact, $Pack.scene.fail_forward, $roles

    $group = [ordered]@{
        id                            = ""
        name                          = ($Pack.title -replace "：", "·开荒：")
        members                       = $MemberIds
        avatar                        = $null
        speaker_strategy              = "smart"
        member_config                 = $memberConfig
        disabled_members              = @()
        allow_self_responses          = $false
        auto_mode_delay_ms            = 0
        generation_mode               = "append"
        generation_mode_join_prefix   = "{{char}}："
        generation_mode_join_suffix   = "（END）"
        fav                           = $true
        hide_muted_sprites            = $true
        chat_id                       = $null
        chats                         = @()
        world_id                      = $WorldName
        scene_name                    = $Pack.scene.name
        scenario                      = $scenarioText
        metadata                      = [ordered]@{
            starter_pack = $true
            pack_slug    = $Pack.slug
            genre        = $Pack.genre
            one_liner    = $Pack.one_liner
            order        = [int]$Pack.order
            stage        = "开荒"
        }
    }

    if ($null -ne $existing) {
        $group.id = $existing.id
        $group.chat_id = $existing.chat_id
        $group.chats = @($existing.chats)
        return Invoke-Troupe -Method "PUT" -Path "/api/groups/$(Encode-PathPart $existing.id)" -Body $group
    }
    Invoke-Troupe -Method "POST" -Path "/api/groups" -Body $group
}

function Ensure-GroupChat {
    param(
        [Parameter(Mandatory = $true)]$Pack,
        [Parameter(Mandatory = $true)]$Group,
        [Parameter(Mandatory = $true)][string]$SpeakerId
    )

    $encodedGroup = Encode-PathPart $Group.id
    $chats = Invoke-Troupe -Method "GET" -Path "/api/groups/$encodedGroup/chats"
    if ($chats -is [System.Array] -and $chats.Count -eq 1 -and $chats[0] -is [System.Array]) {
        $chats = $chats[0]
    }
    $chatList = @($chats)
    if ($chatList -contains "default") {
        return "existing"
    }

    $body = [ordered]@{
        chat_id    = "default"
        greeting   = $Pack.scene.opening
        speaker_id = $SpeakerId
    }
    Invoke-Troupe -Method "POST" -Path "/api/groups/$encodedGroup/chats" -Body $body | Out-Null

    $updated = [ordered]@{}
    foreach ($property in $Group.PSObject.Properties) {
        $updated[$property.Name] = $property.Value
    }
    $updated.chat_id = "default"
    $updated.chats = @("default")
    Invoke-Troupe -Method "PUT" -Path "/api/groups/$encodedGroup" -Body $updated | Out-Null
    return "created"
}

$packs = Get-ChildItem -LiteralPath $PacksDir -Filter "*.json" |
    Where-Object { $_.Name -match '^\d{2}-' } |
    Sort-Object Name |
    ForEach-Object { Get-Content -Raw -Encoding utf8 $_.FullName | ConvertFrom-Json }

if ($packs.Count -eq 0) { throw "没有找到开局包：$PacksDir" }

$report = @()
foreach ($pack in $packs) {
    $worldName = Ensure-World -Pack $pack

    $characterIds = [ordered]@{}
    $characterResults = @()
    foreach ($character in $pack.characters) {
        $saved = Ensure-Character -Pack $pack -Character $character
        $characterIds[$character.name] = $saved.id
        Ensure-Actor -Pack $pack -Character $character -CharacterId $saved.id -WorldName $worldName | Out-Null
        $characterResults += [ordered]@{
            name = $saved.name
            id   = $saved.id
        }
    }

    $speaker = $pack.characters | Where-Object { $_.name -eq $pack.scene.opening_speaker } | Select-Object -First 1
    if ($null -eq $speaker) { throw "$($pack.title)：开场发言者不在角色表中。" }
    $speakerId = $characterIds[$speaker.name]
    if ([string]::IsNullOrWhiteSpace($speakerId)) { throw "$($pack.title)：开场发言者没有角色 id。" }

    $memberIds = @($speakerId)
    foreach ($character in $pack.characters) {
        if ($character.name -ne $speaker.name) {
            $memberIds += $characterIds[$character.name]
        }
    }

    $group = Ensure-Group -Pack $pack -WorldName $worldName -SpeakerId $speakerId -MemberIds $memberIds
    $chatState = Ensure-GroupChat -Pack $pack -Group $group -SpeakerId $speakerId

    $chat = Get-Maybe -Path "/api/groups/$(Encode-PathPart $group.id)/chats/default"
    $firstMessage = $null
    if ($null -ne $chat -and $chat.messages.Count -gt 0) {
        $firstMessage = [ordered]@{
            name    = $chat.messages[0].name
            is_user = $chat.messages[0].is_user
            length  = $chat.messages[0].mes.Length
        }
    }

    $report += [ordered]@{
        order      = [int]$pack.order
        title      = $pack.title
        slug       = $pack.slug
        world      = $worldName
        characters = $characterResults
        speaker    = $speaker.name
        group      = [ordered]@{
            id      = $group.id
            name    = $group.name
            members = @($group.members)
        }
        chat       = $chatState
        first_message = $firstMessage
    }
}

$reportPath = Join-Path (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "..")).Path "target\starter-import-report.json"
$report | ConvertTo-Json -Depth 20 | Set-Content -LiteralPath $reportPath -Encoding utf8
$report | ForEach-Object { [pscustomobject]$_ } |
    Select-Object order, title, world, speaker, @{ n = "group"; e = { $_.group.id } }, chat |
    Format-Table -AutoSize
