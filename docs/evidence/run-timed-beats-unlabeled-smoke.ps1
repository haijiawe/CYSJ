# 验收：单聊没有地点时排的节拍，换场后不会漏进新地点。
# 1) 建一次性单聊（无场景信息）；2) 待两拍让导演排节拍；3) travel_minutes=1440 走进酒馆；
# 4) 检查 recent_events 为空、pending 减少、location 已换。
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chat = 'unlabeled-' + (Get-Date -Format 'yyyyMMddHHmmss')
$client = [System.Net.Http.HttpClient]::new()
$client.Timeout = [TimeSpan]::FromSeconds(240)

function Send($method, $path, $body) {
    $req = [System.Net.Http.HttpRequestMessage]::new($method, "$base$path")
    if ($method -ne 'GET') {
        $json = $body | ConvertTo-Json -Depth 8
        $req.Content = [System.Net.Http.StringContent]::new($json, [System.Text.Encoding]::UTF8, 'application/json')
    }
    $resp = $client.SendAsync($req).GetAwaiter().GetResult()
    @{ status = [int]$resp.StatusCode; body = $resp.Content.ReadAsStringAsync().GetAwaiter().GetResult() }
}

Send 'POST' "/api/chats/$character/$chat" @{ messages = @(); header = @{} } | Out-Null
$settings = (Send 'GET' "/api/chats/$character/$chat/settings" @{}).body | ConvertFrom-Json
$settings.travel_minutes = 1440
Send 'PUT' "/api/chats/$character/$chat/settings" $settings | Out-Null
Write-Host "created $character/$chat travel=1440"

function Turn($text) {
    $payload = @{ character_id = $character; chat_id = $chat; user_input = $text; mode = 'normal' } | ConvertTo-Json -Depth 5
    $content = [System.Net.Http.StringContent]::new($payload, [System.Text.Encoding]::UTF8, 'application/json')
    $req = [System.Net.Http.HttpRequestMessage]::new('POST', "$base/api/generate")
    $req.Content = $content
    $resp = $client.SendAsync($req, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
    $stream = $resp.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
    $reader = [System.IO.StreamReader]::new($stream)
    while (-not $reader.EndOfStream) {
        $null = $reader.ReadLine()
    }
    $reader.Dispose()
}

function Snapshot($label) {
    $raw = $client.GetStringAsync("$base/api/chats/$character/$chat").GetAwaiter().GetResult()
    $raw | Set-Content -Encoding UTF8 "E:\GitHub\CYSJ-source\docs\evidence\unlabeled-$label.json"
    $state = $raw | ConvertFrom-Json
    $scene = $state.header.chat_metadata.dimworld_scene_state
    $director = $state.header.chat_metadata.dimworld_director
    Write-Host ("[{0}] clock={1} location='{2}' pending={3} recent={4}" -f $label, $scene.clock_minutes, $scene.location, @($director.pending_beats).Count, @($scene.recent_events).Count)
    foreach ($event in @($scene.recent_events | Select-Object -Last 3)) {
        Write-Host ("  recent: {0}" -f $event)
    }
}

Turn '我靠在栈桥柱子上，听潮水拍石阶。'
Snapshot 't1'
Turn '我低头看石阶缝里的水痕。'
Snapshot 't2'
Turn '我走进镇上的酒馆，在靠门的位子坐下。'
Snapshot 't3'
"chat=$character/$chat" | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\unlabeled-chat.txt'