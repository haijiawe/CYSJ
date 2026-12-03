# 把世界圣经、角色补充和场景补充合并进 starter packs。
# 这个脚本只改 content/starter-packs 下的源文件，不访问本地服务器。
# 可重复运行；已有补充段会先移除再写入，不会重复堆叠。
[CmdletBinding()]
param(
    [string]$PacksDir = (Join-Path $PSScriptRoot "..\content\starter-packs")
)

$ErrorActionPreference = "Stop"
$PacksDir = (Resolve-Path -LiteralPath $PacksDir).Path

function Read-JsonFile {
    param([Parameter(Mandatory = $true)][string]$Path)
    Get-Content -Raw -Encoding utf8 $Path | ConvertFrom-Json
}

function Write-JsonFile {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)]$Value
    )
    $Value | ConvertTo-Json -Depth 40 | Set-Content -LiteralPath $Path -Encoding utf8
}

function Remove-AppendedBlock {
    param(
        [string]$Text,
        [string]$Marker
    )
    if ([string]::IsNullOrWhiteSpace($Text)) { return "" }
    $index = $Text.IndexOf($Marker)
    if ($index -ge 0) { return $Text.Substring(0, $index).TrimEnd() }
    return $Text.TrimEnd()
}

function Add-UniqueString {
    param(
        [object[]]$Items,
        [string]$Value
    )
    $list = @($Items)
    if ($list -notcontains $Value) { $list += $Value }
    return $list
}

$worldBibles = @{}
foreach ($world in (Read-JsonFile (Join-Path $PacksDir "world-bibles.json")).worlds) {
    $worldBibles[$world.slug] = $world
}

$characterBibles = @{}
foreach ($character in (Read-JsonFile (Join-Path $PacksDir "character-bibles.json")).characters) {
    $characterBibles[$character.name] = $character
}

$sceneGrounding = @{}
foreach ($scene in (Read-JsonFile (Join-Path $PacksDir "scene-grounding.json")).scenes) {
    $sceneGrounding["$($scene.base_slug)|$($scene.stage)"] = $scene
}

$directorDecks = Read-JsonFile (Join-Path $PacksDir "director-decks.json")
$directorWorlds = @{}
foreach ($world in $directorDecks.worlds) { $directorWorlds[$world.slug] = $world }
$directorCharacters = @{}
foreach ($character in $directorDecks.characters) { $directorCharacters[$character.name] = $character }
$directorScenes = @{}
foreach ($scene in $directorDecks.scenes) { $directorScenes["$($scene.base_slug)|$($scene.stage)"] = $scene }

function New-WorldEntry {
    param(
        [string]$Comment,
        [object[]]$Keys,
        [string]$Content,
        [int]$Probability = 100
    )
    [pscustomobject][ordered]@{
        comment        = $Comment
        keys           = @($Keys)
        constant       = $false
        content        = $Content
        probability    = $Probability
        useProbability = $true
    }
}

function Get-DirectorEntries {
    param([Parameter(Mandatory = $true)]$World)

    $clueText = (@($World.mystery.clues) -join "；")
    $falseText = (@($World.mystery.false_leads) | ForEach-Object { "· $_" }) -join "`n"
    $mysteryContent = @"
核心谜题：$($World.mystery.question)
三个错误答案：
$falseText
真相（只用于保持线索一致，不主动说出）：$($World.mystery.truth)
线索阶梯：$clueText
"@

    $clockContent = "只在玩家拖延、失败、回避或主动放弃时推进，一次一格；推进前先给可见征兆，再让后果发生。`n" +
        ((@($World.clocks) | ForEach-Object {
            $steps = @($_.steps)
            "$($_.name)：1) $($steps[0])；2) $($steps[1])；3) $($steps[2])"
        }) -join "`n")

    $omenLines = (@($World.omens) | ForEach-Object -Begin { $i = 1 } -Process { "$i. $_"; $i++ }) -join "`n"
    $omenContent = "每场最多用一条，不解释来源；已经出现过的那条不要再用。`n$omenLines"

    @(
        (New-WorldEntry -Comment "幕后真相" -Keys @($World.mystery_keywords) -Content $mysteryContent),
        (New-WorldEntry -Comment "势力时钟" -Keys @($World.clock_keywords) -Content $clockContent),
        (New-WorldEntry -Comment "随机预兆" -Keys @($World.omen_keywords) -Content $omenContent -Probability 40)
    )
}

$packFiles = Get-ChildItem -LiteralPath $PacksDir -Filter "*.json" |
    Where-Object { $_.Name -match '^\d{2}-' } |
    Sort-Object Name

foreach ($file in $packFiles) {
    $pack = Read-JsonFile $file.FullName
    $worldBible = $worldBibles[$pack.slug]
    if ($null -eq $worldBible) { throw "$($pack.slug)：缺少世界圣经。" }
    $directorWorld = $directorWorlds[$pack.slug]
    if ($null -eq $directorWorld) { throw "$($pack.slug)：缺少导演层。" }

    # 世界圣经：保留运行时需要的摘要字段，完整内容留在 world-bibles.json。
    $pack.world | Add-Member -NotePropertyName "bible" -NotePropertyValue ([ordered]@{
        fixed_facts  = @($worldBible.fixed_facts)
        locations    = @($worldBible.locations)
        factions     = @($worldBible.factions)
        timeline     = @($worldBible.timeline)
        taboos       = @($worldBible.taboos)
        sensory      = @($worldBible.sensory)
        rumors       = @($worldBible.rumors)
        story_engines = @($worldBible.story_engines)
    }) -Force

    $bibleComments = @($worldBible.entries | ForEach-Object { $_.comment })
    $directorComments = @("幕后真相", "势力时钟", "随机预兆")
    $existingEntries = @($pack.world.entries | Where-Object { $_.comment -notin $bibleComments -and $_.comment -notin $directorComments })
    $entries = @()
    $entries += $existingEntries
    foreach ($entry in $worldBible.entries) {
        $entries += New-WorldEntry -Comment $entry.comment -Keys @($entry.keys) -Content $entry.content
    }
    $entries += Get-DirectorEntries -World $directorWorld
    $pack.world.entries = $entries

    foreach ($character in $pack.characters) {
        $bible = $characterBibles[$character.name]
        if ($null -eq $bible) { throw "$($pack.title)：角色「$($character.name)」缺少补充。" }
        $leverage = $directorCharacters[$character.name]
        if ($null -eq $leverage) { throw "$($pack.title)：角色「$($character.name)」缺少把柄。" }

        $descBase = Remove-AppendedBlock -Text $character.description -Marker "【角色固定事实】"
        $character.description = $descBase + "`n`n【角色固定事实】`n外貌：$($bible.appearance)`n日常：$($bible.daily)`n关系：$($bible.relationships)"

        $persBase = Remove-AppendedBlock -Text $character.personality -Marker "【行为与知识边界】"
        $knows = (@($bible.knows) -join "；")
        $unknown = (@($bible.unknown) -join "；")
        $character.personality = $persBase + "`n`n【行为与知识边界】`n说话方式：$($bible.voice)`n知道：$knows。`n不知道/会误判：$unknown。`n压力下：$($bible.under_pressure)`n松口条件：$($bible.reveal_trigger)`n把柄：$($leverage.leverage)"

        $exampleBase = Remove-AppendedBlock -Text $character.mes_example -Marker "【补充对话】"
        $character.mes_example = $exampleBase + "`n`n【补充对话】`n$($bible.example)"

        $character.group_only_greetings = @(Add-UniqueString -Items @($character.group_only_greetings) -Value $bible.group_greeting)
        $character.alternate_greetings = @(Add-UniqueString -Items @($character.alternate_greetings) -Value $bible.alternate_greeting)
        $tags = @($character.tags)
        foreach ($tag in @($bible.tags)) {
            if ($tags -notcontains $tag) { $tags += $tag }
        }
        $character.tags = $tags
    }

    $openingGrounding = $sceneGrounding["$($pack.slug)|开荒"]
    if ($null -eq $openingGrounding) { throw "$($pack.slug)：缺少开荒场景补充。" }
    $openingDirector = $directorScenes["$($pack.slug)|开荒"]
    if ($null -eq $openingDirector) { throw "$($pack.slug)：缺少开荒隐藏事实。" }
    $pack.scene | Add-Member -NotePropertyName "grounding" -NotePropertyValue $openingGrounding.grounding -Force
    $pack.scene | Add-Member -NotePropertyName "approaches" -NotePropertyValue @($openingGrounding.approaches) -Force
    $pack.scene | Add-Member -NotePropertyName "complications" -NotePropertyValue @($openingGrounding.complications) -Force
    $pack.scene | Add-Member -NotePropertyName "aftermath" -NotePropertyValue @($openingGrounding.aftermath) -Force
    $pack.scene | Add-Member -NotePropertyName "hidden_fact" -NotePropertyValue $openingDirector.hidden_fact -Force
    $pack.scene | Add-Member -NotePropertyName "fail_forward" -NotePropertyValue $openingDirector.fail_forward -Force

    Write-JsonFile -Path $file.FullName -Value $pack
}

# 中期 / 后期：把场景补充和导演层写进 stages.json。
$stagesPath = Join-Path $PacksDir "stages.json"
$stagePack = Read-JsonFile $stagesPath
foreach ($stage in $stagePack.stages) {
    $grounding = $sceneGrounding["$($stage.base_slug)|$($stage.stage)"]
    if ($null -eq $grounding) { throw "$($stage.base_slug) / $($stage.stage)：缺少场景补充。" }
    $directorScene = $directorScenes["$($stage.base_slug)|$($stage.stage)"]
    if ($null -eq $directorScene) { throw "$($stage.base_slug) / $($stage.stage)：缺少隐藏事实。" }
    $stage | Add-Member -NotePropertyName "grounding" -NotePropertyValue $grounding.grounding -Force
    $stage | Add-Member -NotePropertyName "approaches" -NotePropertyValue @($grounding.approaches) -Force
    $stage | Add-Member -NotePropertyName "complications" -NotePropertyValue @($grounding.complications) -Force
    $stage | Add-Member -NotePropertyName "aftermath" -NotePropertyValue @($grounding.aftermath) -Force
    $stage | Add-Member -NotePropertyName "hidden_fact" -NotePropertyValue $directorScene.hidden_fact -Force
    $stage | Add-Member -NotePropertyName "fail_forward" -NotePropertyValue $directorScene.fail_forward -Force
}
Write-JsonFile -Path $stagesPath -Value $stagePack

[pscustomobject]@{
    packs       = @($packFiles).Count
    characters  = $characterBibles.Count
    worlds      = $worldBibles.Count
    stage_scenes = @($stagePack.stages).Count
    opening_scenes = @($packFiles).Count
    director_worlds = $directorWorlds.Count
    director_scenes = $directorScenes.Count
} | Format-List

