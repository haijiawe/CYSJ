# 编译 Windows SAPI 离线语音小工具。
#
# 只用系统自带的 .NET Framework 4.x 编译器，不需要 NuGet 或网络。
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path $csc)) {
    throw "找不到 .NET Framework 编译器: $csc"
}
$reference = Join-Path ${env:ProgramFiles(x86)} 'Reference Assemblies\Microsoft\Framework\.NETFramework\v4.8\System.Speech.dll'
if (-not (Test-Path $reference)) {
    $reference = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\WPF\System.Speech.dll'
}
if (-not (Test-Path $reference)) {
    throw '找不到 System.Speech.dll'
}

$bin = Join-Path $root 'bin'
New-Item -ItemType Directory -Path $bin -Force | Out-Null
$output = Join-Path $bin 'SpeechTool.exe'
& $csc /nologo /optimize+ /target:exe "/out:$output" "/r:$reference" (Join-Path $root 'SpeechTool.cs')
if ($LASTEXITCODE -ne 0) {
    throw "csc 失败，退出码 $LASTEXITCODE"
}
Write-Host "built $output"
