# Install, update and uninstall with the Windows installer, on a CI machine.
#
#   packaging/windows/smoke.ps1 -Setup file.exe -Version 1.2.3
param([string]$Setup, [string]$Version)
$ErrorActionPreference = "Stop"
$dir = "$env:LOCALAPPDATA\Programs\onepaint"
$app = "$dir\onepaint.exe"
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\onepaint"
function Check([bool]$ok, [string]$what) { if (-not $ok) { throw "smoke: $what" }; "ok: $what" }
function Run([string]$file, [string[]]$with) {
  $p = Start-Process $file -ArgumentList $with -PassThru
  if (-not $p.WaitForExit(120000)) { $p.Kill(); throw "smoke: $file $with did not finish" }
  $p.ExitCode
}

Check ((Run $Setup @("/S")) -eq 0) "installs silently"
Check ((Test-Path $app) -and (Test-Path "$dir\uninstall.exe")) "the app and its uninstaller are there"
Check ((Get-ItemProperty $key).DisplayVersion -eq $Version) "listed in Installed apps"
Check (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\onepaint.lnk") "in the Start menu"
Check ((Get-ItemProperty "HKCU:\Software\Classes\.happypaint")."(default)" -eq "onepaint.drawing") "opens .happypaint files"
Check ((Get-Item $app).VersionInfo.ProductName -eq "onepaint") "the exe has its details"
Check ((Run $app @("--version")) -eq 0) "the app runs"

# An update while the exe is in use: the installer waits, replaces it and
# opens it. A read-only handle blocks writing just as a running exe does.
Set-Content -Path "$dir\README.md" -Value "old"
$held = [IO.File]::Open($app, "Open", "Read", "Read")
$update = Start-Process $Setup -ArgumentList "/UPDATE" -PassThru
Start-Sleep 5
Check (-not $update.HasExited) "the update waits for the app"
Check ((Get-Content "$dir\README.md" -First 1) -eq "old") "nothing is replaced while it waits"
$held.Close()
Check ($update.WaitForExit(60000) -and $update.ExitCode -eq 0) "the update finishes"
Check ((Get-Content "$dir\README.md" -First 1) -ne "old") "the files are replaced"
Start-Sleep 2
$again = Get-Process onepaint -ErrorAction SilentlyContinue
if ($again) { "ok: the app was opened again"; $again | Stop-Process -Force; Start-Sleep 2 }
else { "::warning::the app was not running after the update (a machine without a graphics card may close it)" }

# The uninstaller runs from a copy of itself, so wait for the files to go.
Run "$dir\uninstall.exe" @("/S") | Out-Null
foreach ($i in 1..30) { if (-not (Test-Path $dir)) { break }; Start-Sleep 1 }
Check (-not (Test-Path $dir)) "uninstalls"
Check (-not (Test-Path $key)) "no longer listed"
