# 故事时间默认关闭的真实验收：建一个一次性单聊，换一次地点，
# 核对场景时钟是否保持 0、回复里是否还出现具体天数/钟点。
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chat = 'notimecheck-' + (Get-Date -Format 'yyyyMMddHHmmss')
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

$before = State
Write-Host "before clock=$($before.scene.clock_minutes) place=$($before.scene.location)"

$r1 = Turn '我把杯子搁在吧台上，慢慢坐下。'
Write-Host "turn1 events=$($r1.events) chars=$($r1.reply.Length) has_time=$($r1.reply -match '第\s*\d+\s*天|\d{1,2}:\d{2}')"

$r2 = Turn '我起身推开木门，沿着石阶往码头走去。'
Write-Host "turn2 events=$($r2.events) chars=$($r2.reply.Length) has_time=$($r2.reply -match '第\s*\d+\s*天|\d{1,2}:\d{2}')"

$after = State
Write-Host "after clock=$($after.scene.clock_minutes) place=$($after.scene.location) weather=$($after.scene.weather)"
Write-Host '--- reply1 ---'
Write-Host $r1.reply
Write-Host '--- reply2 ---'
Write-Host $r2.reply
@{ chat = "$character/$chat"; before = $before.scene; after = $after.scene; reply1 = $r1.reply; reply2 = $r2.reply } |
    ConvertTo-Json -Depth 8 | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\story-time-off-smoke.json'
"chat=$character/$chat" | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\story-time-off-chat.txt'