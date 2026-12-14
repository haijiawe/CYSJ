# 时间/天气彻底移除后的真实验收：
# 1) 新建一次性单聊；2) 吧台两拍；3) 换场到码头再一拍；
# 4) 检查 state 里 day/time_of_day/weather/clock 全空，回复不报天数钟点。
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chat = 'notimeweather-' + (Get-Date -Format 'yyyyMMddHHmmss')
$client = [System.Net.Http.HttpClient]::new()
$client.Timeout = [TimeSpan]::FromSeconds(240)

function Post-Json($path, $body) {
    $json = $body | ConvertTo-Json -Depth 8
    $content = [System.Net.Http.StringContent]::new($json, [System.Text.Encoding]::UTF8, 'application/json')
    $resp = $client.PostAsync("$base$path", $content).GetAwaiter().GetResult()
    $text = $resp.Content.ReadAsStringAsync().GetAwaiter().GetResult()
    if (-not $resp.IsSuccessStatusCode) { throw "POST $path -> $([int]$resp.StatusCode) $text" }
    return $text
}

Post-Json "/api/chats/$character/$chat" @{ messages = @(); header = @{} } | Out-Null
Write-Host "created $character/$chat"

function Turn($text) {
    $payload = @{ character_id = $character; chat_id = $chat; user_input = $text; mode = 'normal' } | ConvertTo-Json -Depth 5
    $content = [System.Net.Http.StringContent]::new($payload, [System.Text.Encoding]::UTF8, 'application/json')
    $req = [System.Net.Http.HttpRequestMessage]::new('POST', "$base/api/generate")
    $req.Content = $content
    $resp = $client.SendAsync($req, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
    if (-not $resp.IsSuccessStatusCode) {
        $err = $resp.Content.ReadAsStringAsync().GetAwaiter().GetResult()
        throw "generate -> $([int]$resp.StatusCode) $err"
    }
    $stream = $resp.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
    $reader = [System.IO.StreamReader]::new($stream)
    $reply = ''
    $events = 0
    while (-not $reader.EndOfStream) {
        $line = $reader.ReadLine()
        if ($null -eq $line) { break }
        if (-not $line.StartsWith('data:')) { continue }
        $json = $line.Substring(5).Trim()
        if (-not $json -or $json -eq '[DONE]') { continue }
        $events++
        try {
            $evt = $json | ConvertFrom-Json
            if ($evt.delta) { $reply += $evt.delta }
            elseif ($evt.type -eq 'delta' -and $evt.text) { $reply += $evt.text }
        } catch { }
    }
    $reader.Dispose()
    return @{ reply = $reply; events = $events }
}

function State() {
    $raw = $client.GetStringAsync("$base/api/chats/$character/$chat/state").GetAwaiter().GetResult()
    return $raw | ConvertFrom-Json
}

function Scene-Brief($scene) {
    return [ordered]@{
        location = $scene.location
        present = $scene.present
        recent_events = $scene.recent_events
        day = $scene.day
        time_of_day = $scene.time_of_day
        weather = $scene.weather
        clock_minutes = $scene.clock_minutes
        location_weather_count = @($scene.location_weather.PSObject.Properties).Count
    }
}

$before = State
Write-Host "before place=$($before.scene.location) day=$($before.scene.day) tod=$($before.scene.time_of_day) weather=$($before.scene.weather)"

$r1 = Turn '我把杯子搁在吧台上，慢慢坐下。'
Write-Host "turn1 events=$($r1.events) chars=$($r1.reply.Length) has_time=$($r1.reply -match '第\s*\d+\s*天|\d{1,2}:\d{2}|上午|下午|傍晚|夜里')"

$r2 = Turn '我起身推开木门，沿着石阶往码头走去。'
Write-Host "turn2 events=$($r2.events) chars=$($r2.reply.Length) has_time=$($r2.reply -match '第\s*\d+\s*天|\d{1,2}:\d{2}|上午|下午|傍晚|夜里')"

$mid = State
Write-Host "mid place=$($mid.scene.location) day=$($mid.scene.day) tod=$($mid.scene.time_of_day) weather=$($mid.scene.weather)"

$r3 = Turn '我站在栈桥边，问身边的人：现在是什么时候？天怎么样？'
Write-Host "turn3 events=$($r3.events) chars=$($r3.reply.Length)"

$after = State
Write-Host "after place=$($after.scene.location) day=$($after.scene.day) tod=$($after.scene.time_of_day) weather=$($after.scene.weather)"
Write-Host '--- reply1 ---'
Write-Host $r1.reply
Write-Host '--- reply2 ---'
Write-Host $r2.reply
Write-Host '--- reply3 ---'
Write-Host $r3.reply

@{ chat = "$character/$chat"; before = (Scene-Brief $before.scene); mid = (Scene-Brief $mid.scene); after = (Scene-Brief $after.scene); reply1 = $r1.reply; reply2 = $r2.reply; reply3 = $r3.reply } |
    ConvertTo-Json -Depth 8 | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\no-time-weather-smoke.json'
"chat=$character/$chat" | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\no-time-weather-chat.txt'