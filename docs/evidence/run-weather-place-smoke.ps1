# 按地点天气验收：码头（细雨）→ 酒馆（晴）→ 回码头（细雨）
$ErrorActionPreference = 'Stop'
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chatId = "weatherplace-$(Get-Date -Format 'yyyyMMddHHmmss')"
$evidence = $PSScriptRoot

Add-Type -AssemblyName System.Net.Http
$client = New-Object System.Net.Http.HttpClient
$client.Timeout = [TimeSpan]::FromMinutes(10)

function Send-Sse([string]$url, $payload) {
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

function Get-Chat([string]$chat) {
    $tmp = Join-Path $env:TEMP "wp-$chat.json"
    & curl.exe -s "$base/api/chats/$character/$chat" -o $tmp
    return [IO.File]::ReadAllText($tmp, [Text.Encoding]::UTF8) | ConvertFrom-Json
}

function Get-Scene([string]$chat) {
    $json = Get-Chat $chat
    $meta = $json.header.chat_metadata.dimworld_scene_state
    return [pscustomobject]@{
        clock    = $meta.clock_minutes
        period   = $meta.time_of_day
        weather  = $meta.weather
        place    = $meta.location
        by_place = ($meta.location_weather | ConvertTo-Json -Compress)
        events   = @($meta.recent_events).Count
    }
}

function Get-State([string]$chat) {
    $tmp = Join-Path $env:TEMP "wp-state-get-$chat.json"
    & curl.exe -s "$base/api/chats/$character/$chat/state" -o $tmp
    return [IO.File]::ReadAllText($tmp, [Text.Encoding]::UTF8) | ConvertFrom-Json
}

function Put-State([string]$chat, $scene, $beliefs) {
    $payload = @{ scene = $scene; beliefs = @($beliefs) } | ConvertTo-Json -Depth 10
    $file = Join-Path $env:TEMP "wp-state-$chat.json"
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText($file, $payload, $utf8)
    $out = Join-Path $env:TEMP "wp-state-out-$chat.json"
    & curl.exe -s -X PUT -H 'Content-Type: application/json' --data-binary "@$file" "$base/api/chats/$character/$chat/state" -o $out
    return [IO.File]::ReadAllText($out, [Text.Encoding]::UTF8) | ConvertFrom-Json
}

$rows = @()
function Record([string]$label, [string]$reply) {
    $scene = Get-Scene $chatId
    $script:rows += [pscustomobject]@{
        step = $label; clock = $scene.clock; place = $scene.place; weather = $scene.weather
        by_place = $scene.by_place; events = $scene.events; reply_len = $reply.Length
    }
    Write-Output ("{0} clock={1} place=[{2}] weather=[{3}] map={4}" -f $label, $scene.clock, $scene.place, $scene.weather, $scene.by_place)
}

# 1) 码头开场：先让导演写一场雨。
$reply = Send-Sse "$base/api/generate" @{ character_id = $character; chat_id = $chatId; user_input = '渔船，我回码头了。今天海面看着有点不对劲，你抬头看看天。'; mode = 'normal' }
$reply | Set-Content -LiteralPath (Join-Path $evidence 'weatherplace-t1-reply.txt') -Encoding UTF8
Record 't1' $reply

# 2) 固定两地天气，验证换场恢复：码头细雨，酒馆晴。
$state = Get-State $chatId
$scene = $state.scene
$scene.location = '码头'
$scene.weather = '细雨'
$scene | Add-Member -NotePropertyName location_weather -NotePropertyValue @{ '码头' = '细雨'; '镇上的酒馆' = '晴' } -Force
$saved = Put-State $chatId $scene @($state.beliefs)
$savedScene = $saved.scene
Write-Output ("seeded place=[{0}] weather=[{1}] map={2}" -f $savedScene.location, $savedScene.weather, ($savedScene.location_weather | ConvertTo-Json -Compress))
Record 'seeded' ''

# 3) 走进酒馆：应恢复“晴”。
$reply = Send-Sse "$base/api/generate" @{ character_id = $character; chat_id = $chatId; user_input = '我推门走进镇上的酒馆，在角落坐下，把湿外套搭在椅背上。'; mode = 'normal' }
$reply | Set-Content -LiteralPath (Join-Path $evidence 'weatherplace-t2-reply.txt') -Encoding UTF8
Record 't2-酒馆' $reply

# 4) 回码头：应恢复“细雨”。
$reply = Send-Sse "$base/api/generate" @{ character_id = $character; chat_id = $chatId; user_input = '我起身推门出去，回到码头，站在栈桥边。'; mode = 'normal' }
$reply | Set-Content -LiteralPath (Join-Path $evidence 'weatherplace-t3-reply.txt') -Encoding UTF8
Record 't3-回码头' $reply

$rows | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $evidence 'weatherplace-turns.json') -Encoding UTF8
Write-Output "chat=$chatId"