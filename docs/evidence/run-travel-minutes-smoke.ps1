# 验收：会话级换场耗时（travel_minutes）真的被换场读取。
# 1) 建一次性单聊；2) PUT settings.travel_minutes=5；3) 走两步；4) 读回时钟增量。
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chat = 'travelcheck-' + (Get-Date -Format 'yyyyMMddHHmmss')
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
$settings.travel_minutes = 5
$saved = Send 'PUT' "/api/chats/$character/$chat/settings" $settings
Write-Host "settings PUT=$($saved.status) travel_minutes=$((($saved.body | ConvertFrom-Json).travel_minutes))"

# 越界必须被拒。
$bad = (Send 'GET' "/api/chats/$character/$chat/settings" @{}).body | ConvertFrom-Json
$bad.travel_minutes = 0
$rejected = Send 'PUT' "/api/chats/$character/$chat/settings" $bad
Write-Host "invalid PUT=$($rejected.status) body=$($rejected.body)"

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

Write-Host "turn1 bytes=$(Turn '我把杯子搁在吧台上，慢慢坐下。')"
Write-Host "turn2 bytes=$(Turn '我起身推开木门，沿着石阶往码头走去。')"

$raw = $client.GetStringAsync("$base/api/chats/$character/$chat").GetAwaiter().GetResult()
$raw | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\travel-minutes-state.json'
$state = $raw | ConvertFrom-Json
$scene = $state.header.chat_metadata.dimworld_scene_state
Write-Host ("scene location={0} clock_minutes={1} time_of_day={2}" -f $scene.location, $scene.clock_minutes, $scene.time_of_day)
"chat=$character/$chat" | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\travel-minutes-chat.txt'