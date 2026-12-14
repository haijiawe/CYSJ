# 验收：群聊换场也触发定时世界节拍（与单聊同一套机制）。
# 1) 建一次性群与群会话；2) travel_minutes=1440；3) 两轮对话让导演排期；
# 4) 换场后读回群会话状态，确认到点节拍进了 recent_events。
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$base = 'http://127.0.0.1:8014'
$stamp = Get-Date -Format 'yyyyMMddHHmmss'
$chat = "beatcheck-$stamp"
$client = [System.Net.Http.HttpClient]::new()
$client.Timeout = [TimeSpan]::FromSeconds(300)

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

$groupBody = Send 'POST' '/api/groups' @{
    name = "节拍验收·码头-$stamp"
    members = @('huanggu_lan', 'weilai_ling')
    speaker_strategy = 'smart'
}
$group = $groupBody.body | ConvertFrom-Json
$groupId = $group.id
Write-Host "group=$groupId members=$($group.members -join ',')"

$created = Send 'POST' "/api/groups/$groupId/chats" @{ chat_id = $chat }
Write-Host "chat create=$($created.status)"

$settings = (Send 'GET' "/api/groups/$groupId/chats/$chat/settings" @{}).body | ConvertFrom-Json
$settings.travel_minutes = 1440
$saved = Send 'PUT' "/api/groups/$groupId/chats/$chat/settings" $settings
Write-Host "settings PUT=$($saved.status) travel_minutes=$((($saved.body | ConvertFrom-Json).travel_minutes))"

function Turn($text) {
    $payload = @{ user_input = $text } | ConvertTo-Json -Depth 5
    $content = [System.Net.Http.StringContent]::new($payload, [System.Text.Encoding]::UTF8, 'application/json')
    $req = [System.Net.Http.HttpRequestMessage]::new('POST', "$base/api/groups/$groupId/chats/$chat/generate")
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
    $raw = $client.GetStringAsync("$base/api/groups/$groupId/chats/$chat").GetAwaiter().GetResult()
    $raw | Set-Content -Encoding UTF8 "E:\GitHub\CYSJ-source\docs\evidence\timed-beats-group-$label.json"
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

Write-Host "turn1 bytes=$(Turn '我站在码头边，看潮水拍石阶。')"
Snapshot 'turn1'
Write-Host "turn2 bytes=$(Turn '我沿着栈桥往里走，听仓库那边的动静。')"
Snapshot 'turn2'
Write-Host "turn3 bytes=$(Turn '我走进镇上的酒馆，在靠门的位子坐下。')"
Snapshot 'turn3'

"group=$groupId chat=$chat" | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\timed-beats-group-chat.txt'