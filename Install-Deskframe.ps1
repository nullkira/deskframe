[CmdletBinding()]
param([switch]$ReplaceExisting)
$ErrorActionPreference = 'Stop'
$sourceExe = Join-Path $PSScriptRoot 'deskframe.exe'
if (!(Test-Path -LiteralPath $sourceExe -PathType Leaf)) {
    throw 'Extract the portable ZIP before running the installer.'
}
$destination = Join-Path $env:LOCALAPPDATA 'Programs\Deskframe'
$exe = Join-Path $destination 'deskframe.exe'
if ((Test-Path -LiteralPath $exe) -and !$ReplaceExisting) {
    throw "Deskframe is already installed at $exe. Close it and pass -ReplaceExisting to upgrade."
}
$programs = [Environment]::GetFolderPath('Programs')
$linkPath = Join-Path $programs 'Deskframe.lnk'
if ((Test-Path -LiteralPath $linkPath) -and !(Test-Path -LiteralPath $exe)) {
    throw "A Start menu item already exists at $linkPath."
}
New-Item -Path $destination -ItemType Directory -Force | Out-Null
Copy-Item -LiteralPath $sourceExe -Destination $exe -Force:$ReplaceExisting
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($linkPath)
$link.TargetPath = $exe
$link.WorkingDirectory = $destination
$link.Description = 'Arrange application windows on the Windows desktop'
$link.Save()
Write-Output "Installed $exe"
