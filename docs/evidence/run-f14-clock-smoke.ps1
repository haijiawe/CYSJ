# F14 故事时钟真实验收：建一个一次性单聊，走两步（原地 → 换地点），
# 然后从会话接口里核对 scene_state.clock_minutes 是否被推进。
# 注意：Windows PowerShell 5.1 的 Invoke-WebRequest 读 SSE 会 NullReference，这里用 HttpClient。
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$base = 'http://127.0.0.1:8014'
$character = 'huanggu_lan'
$chat = 'timecheck-' + (Get-Date -Format 'yyyyMMddHHmmss')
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

$r1 = Turn '我把杯子搁在吧台上，慢慢坐下。'
Write-Host "turn1 events=$($r1.events) chars=$($r1.reply.Length)"
$r2 = Turn '我起身推开木门，沿着石阶往码头走去。'
Write-Host "turn2 events=$($r2.events) chars=$($r2.reply.Length)"

$raw = $client.GetStringAsync("$base/api/chats/$character/$chat").GetAwaiter().GetResult()
$state = $raw | ConvertFrom-Json
Write-Host '--- scene_state ---'
$state.scene_state | ConvertTo-Json -Depth 6
$raw | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\f14-clock-state-run2.json'
"chat=$character/$chat" | Set-Content -Encoding UTF8 'E:\GitHub\CYSJ-source\docs\evidence\f14-clock-chat.txt'
