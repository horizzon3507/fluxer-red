# Installs, opens and uninstalls the app with the installer in the folder $Bundle.
param([Parameter(Mandatory)][string]$Bundle)
$ErrorActionPreference = "Stop"
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\io.github.horizzon3507.fluxer-red"

# Alone in a folder, as a person downloads it.
$alone = New-Item -ItemType Directory (Join-Path $env:TEMP "fluxer-red-setup-$PID")
Copy-Item "$Bundle\*setup*.exe" $alone
$setup = Get-Item "$alone\*.exe"
$run = Start-Process $setup -ArgumentList "--quiet", "--no-launch" -Wait -PassThru
if ($run.ExitCode -ne 0) { throw "the installer ended with $($run.ExitCode)" }

$entry = Get-ItemProperty $key
$entry | Format-List DisplayName, DisplayVersion, InstallLocation, UninstallString
$root = $entry.InstallLocation
foreach ($file in "fluxer-red.exe", "fluxer_red_blood.dll") {
  if (-not (Test-Path (Join-Path $root $file))) { throw "$file was not installed" }
}

$app = Start-Process (Join-Path $root "fluxer-red.exe") -PassThru
Start-Sleep 15
$app.Refresh()
if ($app.HasExited) { throw "the app closed with $($app.ExitCode)" }
if ($app.MainWindowHandle -eq 0) { throw "the app has no window" }
Stop-Process $app
$app.WaitForExit()

Start-Process (Join-Path $root "fluxer-red.exe") -ArgumentList "--uninstall", "--quiet" -Wait
$until = (Get-Date).AddSeconds(60)
while ((Test-Path $root) -or (Test-Path $key)) {
  if ((Get-Date) -gt $until) { throw "the app is still installed" }
  Start-Sleep 1
}
Remove-Item -Recurse $alone
"installed, opened and uninstalled"
