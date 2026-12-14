# 验收：人在原地，时间被导演推过节点时，节拍当场可见地发生。
# 单聊连续 6 拍都待在码头（不换场），检查 pending_beats 何时进入 recent_events。
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chat = 'staybeat-' + (Get-Date -Format 'yyyyMMddHHmmss')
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
Write-Host "created $character/$chat"

function Turn($text) {
    $payload = @{ character_id = $character; chat_id = $chat; user_input = $text; mode = 'normal' } | ConvertTo-Json -Depth 5
    $content = [System.Net.Http.StringContent]::new($payload, [System.Text.Encoding]::UTF8, 'application/json')
    $req = [System.Net.Http.HttpRequestMessage]::new('POST', "$base/api/generate")
    $req.Content = $content
    $resp = $client.SendAsync($req, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
    $stream = $resp.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
    $reader = [System.IO.StreamReader]::new($stream)
    while (-not $reader.EndOfStream) {
        $line = $reader.ReadLine()
        if ($null -eq $line) { break }
    }
    $reader.Dispose()
}

function Snapshot($label) {
    $raw = $client.GetStringAsync("$base/api/chats/$character/$chat").GetAwaiter().GetResult()
    $raw | Set-Content -Encoding UTF8 "E:\GitHub\CYSJ-source\docs\evidence\staybeat-$label.json"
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

$turns = @(
    '我靠在码头栈桥的木柱上，听潮水拍石阶。',
    '我把手插进衣兜，往海面看了很久。',
    '我蹲下来，用指尖碰了碰石阶上的水痕。',
    '我站直身子，活动了一下被海风吹僵的肩。',
    '我低头数着栈桥木板上的裂缝。',
    '我抬头看天，等钟楼的下一声钟。'
)
$index = 0
foreach ($text in $turns) {
    $index++
    Turn $text
    Snapshot ("t$index")
}

"chat=$character/$chat" | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\staybeat-chat.txt'