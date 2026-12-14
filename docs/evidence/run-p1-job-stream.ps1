$ErrorActionPreference = 'Stop'
$root = 'E:\GitHub\CYSJ-source\docs\evidence'
$body = @{
  goal = '用 job.start 在后台执行 echo p1-job-ok，稍等后用 job.status 查一次状态，再用 job.logs 读日志，最后把日志内容原样告诉我。'
  max_steps = 8
  max_tool_calls = 10
  allow_write = $true
  allow_process = $true
  allow_filesystem = $true
  profile = 'all'
} | ConvertTo-Json -Depth 5
$client = [System.Net.Http.HttpClient]::new()
$client.Timeout = [TimeSpan]::FromSeconds(240)
$request = [System.Net.Http.HttpRequestMessage]::new('POST', 'http://127.0.0.1:8014/api/agent/run/stream')
$request.Content = [System.Net.Http.StringContent]::new($body, [System.Text.Encoding]::UTF8, 'application/json')
$response = $client.SendAsync($request, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).Result
"HTTP $([int]$response.StatusCode)"
$stream = $response.Content.ReadAsStreamAsync().Result
$reader = [System.IO.StreamReader]::new($stream)
$lines = [System.Collections.Generic.List[string]]::new()
$handled = @{}
while ($true) {
  $line = $reader.ReadLine()
  if ($null -eq $line) { break }
  $lines.Add($line)
  if ($line -match '"approval_id":"([^"]+)"') {
    $id = $Matches[1]
    if (-not $handled.ContainsKey($id)) {
      $handled[$id] = $true
      $runId = if ($line -match '"run_id":"([^"]+)"') { $Matches[1] } else { '' }
      if ($runId) {
        $decision = [System.Net.Http.StringContent]::new('{"approve":true}', [System.Text.Encoding]::UTF8, 'application/json')
        $url = "http://127.0.0.1:8014/api/agent/runs/$runId/approvals/$id"
        try {
          $result = $client.PostAsync($url, $decision).Result
          "APPROVED $id -> $([int]$result.StatusCode)"
        } catch {
          "APPROVE FAILED $id : $($_.Exception.Message)"
        }
      }
    }
  }
}
$lines | Select-Object -Last 6
$lines | Out-File -LiteralPath (Join-Path $root 'p1-job-sse.log') -Encoding utf8