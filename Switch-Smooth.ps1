#requires -Version 5.1
param([Parameter(Mandatory)][ValidateSet('Original', 'RustSearch', 'Tools', 'V061', 'V062', 'V063', 'V064', 'V065', 'Custom')][string]$Version)

$ErrorActionPreference = 'Stop'
$directory = Join-Path $env:LOCALAPPDATA 'Programs\Smooth'
$app = Join-Path $directory 'smooth.exe'
$files = @{
    Custom = Join-Path $PSScriptRoot 'out\smooth-custom.exe'
    V065 = Join-Path $PSScriptRoot 'out\smooth-0.6.5.exe'
    V064 = Join-Path $PSScriptRoot 'out\smooth-0.6.4.exe'
    V063 = Join-Path $PSScriptRoot 'out\smooth-0.6.3.exe'
    V062 = Join-Path $PSScriptRoot 'out\smooth-0.6.2.exe'
    V061 = Join-Path $PSScriptRoot 'out\smooth-0.6.1.exe'
    Tools = Join-Path $PSScriptRoot 'out\smooth-tools.exe'
    Original = Join-Path $directory 'smooth-0.6.0.original.bak'
    RustSearch = Join-Path $PSScriptRoot 'out\smooth.exe'
}
$hashes = @{
    Custom = '92134C3DAB1A791BE4B43443B14A8A60B7A1562F8691397ECEFB13F9E136E8AA'
    V065 = '1DC4D97738B9848B4F1066725108AA31971552D5CB264A2F3F14B798BA91E3BE'
    V064 = 'D6FC13C60AC43E54644385910142DAEDA08D92A4AD8CF4BA7AD3D5A682DF16B7'
    V063 = 'D6628E8BFA9B9E3A02817802D6F147F4EC2C80DFD47F28823526F9BB5B1484D0'
    V062 = '47391657E9DAC66B932066D53F75F4B035DD189BA1921B434866D6B0A614E586'
    V061 = '8FB1D949598692D06103DC53E7EA282B1A25F27AA6B18F3AAE34535FE5C851B9'
    Tools = '7E2CF0CB630956ADE1FAB373363654C44DF1E892EC7CBFE9282D796C14E0EA4F'
    Original = 'BF679294D0C67624F6A3B18CB7696F0D0ABE8DAB573194613A09F0ADFE42CFC8'
    RustSearch = 'FEEA456AA056D1813ABE29E230178B79F756147EA3B115FDFB541C9C3F8965B7'
}

function Confirm-SmoothFile([string]$Path, [string]$Expected) {
    $item = Get-Item -LiteralPath $Path
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint -or (Get-FileHash -LiteralPath $Path).Hash -ne $Expected) {
        throw "Unexpected Smooth file, refusing to replace it. $Path"
    }
}
function Get-SmoothProcesses {
    Get-Process -Name smooth -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app }
}
function Stop-SmoothPanel {
    if (!(Get-SmoothProcesses)) { return }
    $quit = Start-Process -FilePath $app -ArgumentList '--quit' -WindowStyle Hidden -PassThru
    if (!$quit.WaitForExit(12000)) { throw 'Smooth quit timed out.' }
    $end = [DateTime]::UtcNow.AddSeconds(9)
    while ((Get-SmoothProcesses) -and [DateTime]::UtcNow -lt $end) { Start-Sleep -Milliseconds 150 }
    if (Get-SmoothProcesses) { throw 'Smooth is still running. No forced termination.' }
}
function Start-SmoothPanel {
    $panel = Start-Process -FilePath $app -WorkingDirectory $directory -PassThru
    Start-Sleep -Seconds 4
    if ($panel.HasExited -or !(Get-SmoothProcesses | Where-Object { $_.Id -ne $panel.Id })) {
        throw 'The panel or its watchdog did not start.'
    }
    "Running Smooth PID $($panel.Id)"
}
function Set-SmoothBinary([string]$Choice) {
    $stage = Join-Path $directory ("smooth-" + [guid]::NewGuid().ToString('N') + '.tmp')
    try {
        [IO.File]::Copy($files[$Choice], $stage, $false)
        Confirm-SmoothFile $stage $hashes[$Choice]
        Move-Item -LiteralPath $stage -Destination $app -Force
    } finally {
        if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage }
    }
}

if ($env:SMOOTH_HOME -or $env:SMOOTH_TEST) { throw 'Run this outside any portable or test session.' }
if ((Get-FileHash -LiteralPath $app).Hash -eq $hashes[$Version]) {
    "Already installed: $Version"
    return
}
$installedHash=(Get-FileHash -LiteralPath $app).Hash
$old = $hashes.Keys | Where-Object { $hashes[$_] -eq $installedHash }
if (!$old) {throw 'Unknown installed version'}
if ($old -ne 'Original') { Confirm-SmoothFile $files[$old] $hashes[$old] }
Confirm-SmoothFile $app $hashes[$old]
if ($old -eq 'Original' -and !(Test-Path -LiteralPath $files.Original)) {
    [IO.File]::Copy($app, $files.Original, $false)
}
Confirm-SmoothFile $files.Original $hashes.Original
Confirm-SmoothFile $files[$Version] $hashes[$Version]
$changed = $false
Stop-SmoothPanel
try {
    Confirm-SmoothFile $app $hashes[$old]
    Set-SmoothBinary $Version
    $changed = $true
    Confirm-SmoothFile $app $hashes[$Version]
    Start-SmoothPanel
    "Installed $Version. Original: $($files.Original)"
} catch {
    $failure = $_
    if ($changed) {
        Stop-SmoothPanel
        Set-SmoothBinary $old
    }
    Confirm-SmoothFile $app $hashes[$old]
    if (!(Get-SmoothProcesses)) { Start-SmoothPanel }
    throw $failure
}
