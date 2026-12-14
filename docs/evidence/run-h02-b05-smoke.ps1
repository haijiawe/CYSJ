$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$body = @{
  goal = '看一下 README-DEPLOY.md 的前 20 行，用一句话总结这份文档讲什么。不要修改任何文件。'
  max_steps = 6
  max_tool_calls = 6
  allow_write = $false
  allow_process = $false
  allow_filesystem = $true
  profile = 'all'
} | ConvertTo-Json -Depth 5
$client = [System.Net.Http.HttpClient]::new()
$client.Timeout = [TimeSpan]::FromSeconds(300)
$request = [System.Net.Http.HttpRequestMessage]::new('POST', 'http://127.0.0.1:8014/api/agent/run/stream')
$request.Content = [System.Net.Http.StringContent]::new($body, [System.Text.Encoding]::UTF8, 'application/json')
$response = $client.SendAsync($request, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).Result
"HTTP $([int]$response.StatusCode)"
$stream = $response.Content.ReadAsStreamAsync().Result
$reader = [System.IO.StreamReader]::new($stream)
$lines = [System.Collections.Generic.List[string]]::new()
while ($true) {
  $line = $reader.ReadLine()
  if ($null -eq $line) { break }
  $lines.Add($line)
}
$lines | Out-File -LiteralPath 'E:\GitHub\CYSJ-source\docs\evidence\h02-b05-smoke.sse' -Encoding utf8
$lines | Where-Object { $_ -match 'observation|final|error' } | Select-Object -Last 5