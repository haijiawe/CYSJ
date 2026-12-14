# 天气跟随剧情：连续 4 拍同场景对话，逐拍读场景头里的 weather。
$ErrorActionPreference = 'Stop'
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chatId = "weathercheck-$(Get-Date -Format 'yyyyMMddHHmmss')"
$evidence = $PSScriptRoot

Add-Type -AssemblyName System.Net.Http
$client = New-Object System.Net.Http.HttpClient
$client.Timeout = [TimeSpan]::FromMinutes(10)

function Read-Sse([string]$url, $payload) {
    $body = $payload | ConvertTo-Json -Depth 8 -Compress
    $content = New-Object System.Net.Http.StringContent -ArgumentList @($body, [Text.Encoding]::UTF8, 'application/json')
    $request = New-Object System.Net.Http.HttpRequestMessage -ArgumentList @([System.Net.Http.HttpMethod]::Post, $url)
    $request.Content = $content
    $response = $client.SendAsync($request, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).Result
    if (-not $response.IsSuccessStatusCode) {
        throw "HTTP $([int]$response.StatusCode)：$($response.Content.ReadAsStringAsync().Result)"
    }
    $stream = $response.Content.ReadAsStreamAsync().Result
    $reader = New-Object System.IO.StreamReader -ArgumentList @($stream, [Text.Encoding]::UTF8)
    $text = New-Object Text.StringBuilder
    while (-not $reader.EndOfStream) {
        $line = $reader.ReadLine()
        if ($null -eq $line) { break }
        if ($line.StartsWith('data:')) {
            $data = $line.Substring(5).Trim()
            if ($data -eq '[DONE]') { break }
            try {
                $event = $data | ConvertFrom-Json
                if ($event.type -eq 'delta' -and $event.text) { [void]$text.Append($event.text) }
                elseif ($event.type -eq 'error') { throw "SSE error: $($event.message)" }
            } catch { }
        }
    }
    $reader.Dispose()
    $response.Dispose()
    return $text.ToString()
}

function Get-Scene([string]$chat) {
    $tmp = Join-Path $env:TEMP "weather-scene-$chat.json"
    & curl.exe -s "$base/api/chats/$character/$chat" -o $tmp
    $json = [IO.File]::ReadAllText($tmp, [Text.Encoding]::UTF8) | ConvertFrom-Json
    $meta = $json.header.chat_metadata.dimworld_scene_state
    return [pscustomobject]@{
        clock   = $meta.clock_minutes
        day     = $meta.day
        period  = $meta.time_of_day
        weather = $meta.weather
        place   = $meta.location
        events  = @($meta.recent_events).Count
    }
}

$turns = @(
    '渔船，我回码头了。今天海面看着有点不对劲，你抬头看看天。',
    '我把缆绳系上，站在栈桥前等你的下文。风好像起来了？',
    '行，我就在这里不走。你陪我站一会儿，说说这天气会怎么变。',
    '我抬头看天，深吸一口气，听你说。'
)

$rows = @()
$index = 0
foreach ($turn in $turns) {
    $index++
    $reply = Read-Sse "$base/api/generate" @{
        character_id = $character
        chat_id      = $chatId
        user_input   = $turn
        mode         = 'normal'
    }
    $scene = Get-Scene $chatId
    $reply | Set-Content -LiteralPath (Join-Path $evidence "weather-t$index-reply.txt") -Encoding UTF8
    $rows += [pscustomobject]@{ turn = $index; clock = $scene.clock; period = $scene.period; weather = $scene.weather; place = $scene.place; events = $scene.events; reply_len = $reply.Length }
    Write-Output ("t{0} clock={1} period={2} weather=[{3}] place=[{4}] events={5} reply={6}字" -f $index, $scene.clock, $scene.period, $scene.weather, $scene.place, $scene.events, $reply.Length)
}

$rows | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $evidence 'weather-turns.json') -Encoding UTF8
$final = Get-Scene $chatId
Write-Output ("final weather=[{0}] place=[{1}]" -f $final.weather, $final.place)
Write-Output "chat=$chatId"
