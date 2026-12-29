#requires -Version 7.0
param([Parameter(Mandatory)][ValidateSet('WinRust','Windows')][string]$Version)

# Only the user's filesystem classes. Leave virtual folders, Winlogon, other
# users, Explorer's desktop and every other context menu verb alone.
$ErrorActionPreference = 'Stop'
$fileManager = Join-Path $env:ProgramFiles 'winrust-files\rs-files.exe'
$openCommand = '"' + $fileManager + '" "%1"'
$backup = Join-Path $env:LOCALAPPDATA 'Smooth\folder-associations-before.json'
$classes = @('Directory','Drive')
$cu = [Microsoft.Win32.Registry]::CurrentUser
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value

function Get-FolderVerbState([string]$ClassName) {
    $key = $cu.OpenSubKey("Software\Classes\$ClassName\shell\open")
    if (!$key) { return 'Absent' }
    try {
        if ($key.ValueCount -ne 0 -or $key.SubKeyCount -ne 1) { return 'Other' }
        $command = $key.OpenSubKey('command')
        if (!$command) { return 'Other' }
        try {
            if ($command.ValueCount -eq 2 -and $command.SubKeyCount -eq 0 -and
                $command.GetValue('') -ceq $openCommand -and $command.GetValue('DelegateExecute',$null) -ceq '' -and
                $command.GetValueKind('') -eq 'String' -and $command.GetValueKind('DelegateExecute') -eq 'String') {
                return 'WinRust'
            }
            return 'Other'
        } finally { $command.Dispose() }
    } finally { $key.Dispose() }
}

function Remove-CreatedVerb([string]$ClassName) {
    if ((Get-FolderVerbState $ClassName) -ne 'WinRust') { throw "Unrecognised association: $ClassName" }
    $path = "Software\Classes\$ClassName\shell\open"
    $cu.DeleteSubKey("$path\command")
    $cu.DeleteSubKey($path)
    $parent=$cu.OpenSubKey("Software\Classes\$ClassName\shell",$true)
    if ($parent.GetValue('') -ceq 'open') { $parent.DeleteValue('') }
    $parent.Dispose()
}

function Set-WinRustVerb([string]$ClassName) {
    $path = "Software\Classes\$ClassName\shell\open"
    if ((Get-FolderVerbState $ClassName) -ne 'Absent') { throw "Existing association: $ClassName" }
    $k = $cu.CreateSubKey("$path\command")
    try {
        $k.SetValue('', $openCommand, 'String')
        $k.SetValue('DelegateExecute', '', 'String')
        $parent=$cu.OpenSubKey("Software\Classes\$ClassName\shell",$true)
        if ($null -ne $parent.GetValue('')) { throw 'Existing default verb' }
        $parent.SetValue('', 'open', 'String')
        $parent.Dispose()
    } catch {
        $k.Dispose()
        $cu.DeleteSubKey("$path\command")
        $cu.DeleteSubKey($path)
        throw
    } finally { $k.Dispose() }
}

if ($Version -eq 'WinRust' -and !(Test-Path -LiteralPath $fileManager -PathType Leaf)) { throw "Missing $fileManager" }
$before = @{}
foreach ($name in $classes) {
    $before[$name] = Get-FolderVerbState $name
    if ($before[$name] -eq 'Other') { throw "Another application has an association for $name. No changes made." }
}
if (!(Test-Path -LiteralPath $backup)) {
    if ($Version -ne 'WinRust' -or ($before.Values -contains 'WinRust')) { throw 'No original backup. Refusing to overwrite an existing verb.' }
    [ordered]@{Profile=$sid;Captured=(Get-Date -Format o);Original=$before;Command=$openCommand} |
        ConvertTo-Json | Out-File -LiteralPath $backup -Encoding utf8 -NoClobber
}
$saved = Get-Content -LiteralPath $backup -Raw | ConvertFrom-Json
if ($saved.Profile -ne $sid -or $saved.Command -cne $openCommand -or $saved.Original.Directory -ne 'Absent' -or $saved.Original.Drive -ne 'Absent') {
    throw 'The backup does not match this user or installation.'
}
if (-not ('FolderVerbRefresh' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class FolderVerbRefresh {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int change,uint flags,IntPtr first,IntPtr second);
}
'@
}
$changed = @()
try {
    foreach ($name in $classes) {
        if ($Version -eq 'WinRust' -and $before[$name] -eq 'Absent') {
            Set-WinRustVerb $name
            $changed += $name
        } elseif ($Version -eq 'Windows' -and $before[$name] -eq 'WinRust') {
            Remove-CreatedVerb $name
            $changed += $name
        }
        $result = Get-FolderVerbState $name
        if (($result -eq 'WinRust') -ne ($Version -eq 'WinRust') -or $result -eq 'Other') { throw "Verification failed for $name" }
        "$name = $result"
    }
} catch {
    foreach ($name in $changed) {
        if ($before[$name] -eq 'Absent') { Remove-CreatedVerb $name } else { Set-WinRustVerb $name }
    }
    throw
} finally {
    if ($changed.Count) { [FolderVerbRefresh]::SHChangeNotify(0x08000000,0,[IntPtr]::Zero,[IntPtr]::Zero) }
}
