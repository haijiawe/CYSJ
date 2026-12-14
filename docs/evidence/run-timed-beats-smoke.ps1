# 验收：定时世界节拍（timed_beats）由代码到点触发、触发零调用。
# 1) 建一次性单聊；2) travel_minutes=1440，让一次换场跨过一天；
# 3) 多轮对话让导演排期；4) 换场后读回 pending_beats 与 recent_events，确认“到点必然发生”。
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chat = 'beatcheck-' + (Get-Date -Format 'yyyyMMddHHmmss')
$client = [System.Net.Http.HttpClient]::new()
$client.Timeout = [TimeSpan]::FromSeconds(240)

function Send($method, $path, $body) {
    $req = [System.Net.Http.HttpRequestMessage]::new($method, "$base$path")
    if ($method -ne 'GET') {
        $json = $body | ConvertTo-Json -Depth 8
        $req.Content = [System.Net.Http.StringContent]::new($json, [System.Text.Encoding]::UTF8, 'application/json')
    }
    $resp = $client.SendAsync($req).GetAwaiter().GetResult()
    $text = $resp.Content.ReadAsStringAsync().GetAwaiter().GetResult()
    @{ status = [int]$resp.StatusCode; body = $text }
}

Send 'POST' "/api/chats/$character/$chat" @{ messages = @(); header = @{} } | Out-Null
Write-Host "created $character/$chat"

$settings = (Send 'GET' "/api/chats/$character/$chat/settings" @{}).body | ConvertFrom-Json
$settings.travel_minutes = 1440
$saved = Send 'PUT' "/api/chats/$character/$chat/settings" $settings
Write-Host "settings PUT=$($saved.status) travel_minutes=$((($saved.body | ConvertFrom-Json).travel_minutes))"

function Turn($text) {
    $payload = @{ character_id = $character; chat_id = $chat; user_input = $text; mode = 'normal' } | ConvertTo-Json -Depth 5
    $content = [System.Net.Http.StringContent]::new($payload, [System.Text.Encoding]::UTF8, 'application/json')
    $req = [System.Net.Http.HttpRequestMessage]::new('POST', "$base/api/generate")
    $req.Content = $content
    $resp = $client.SendAsync($req, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
    $stream = $resp.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
    $reader = [System.IO.StreamReader]::new($stream)
    $chars = 0
    while (-not $reader.EndOfStream) {
        $line = $reader.ReadLine()
        if ($null -eq $line) { break }
        if ($line.StartsWith('data:')) { $chars += $line.Length }
    }
    $reader.Dispose()
    return $chars
}

function Snapshot($label) {
    $raw = $client.GetStringAsync("$base/api/chats/$character/$chat").GetAwaiter().GetResult()
    $raw | Set-Content -Encoding UTF8 "E:\GitHub\CYSJ-source\docs\evidence\timed-beats-$label.json"
    $state = $raw | ConvertFrom-Json
    $scene = $state.header.chat_metadata.dimworld_scene_state
    $director = $state.header.chat_metadata.dimworld_director
    $beats = @($director.pending_beats)
    Write-Host ("[{0}] clock={1} location={2} pending={3}" -f $label, $scene.clock_minutes, $scene.location, $beats.Count)
    foreach ($beat in $beats) {
        Write-Host ("  beat at={0} text={1}" -f $beat.at_minutes, $beat.text)
    }
    foreach ($event in @($scene.recent_events | Select-Object -Last 4)) {
        Write-Host ("  recent: {0}" -f $event)
    }
}

Write-Host "turn1 bytes=$(Turn '我站在码头边，看着潮水拍石阶，听远处的钟声。')"
Snapshot 'turn1'
Write-Host "turn2 bytes=$(Turn '我沿着栈桥慢慢往里走，想看看仓库那边有什么动静。')"
Snapshot 'turn2'
Write-Host "turn3 bytes=$(Turn '我在仓库门口停下，靠着门框听里面的声音。')"
Snapshot 'turn3'
# 一次换场跨过一整天：所有排期在 24 小时内的节拍都该当场落地。
Write-Host "turn4 bytes=$(Turn '我转身离开码头，往镇上的酒馆走去。')"
Snapshot 'turn4'

"chat=$character/$chat" | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\timed-beats-chat.txt'