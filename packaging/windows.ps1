# Builds the .zip and the installer in target\bundle. Needs `rune` (rune-cli) in the PATH.
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot)

cargo build --release --locked -p fluxer-red
rune bundle -p fluxer-red --bin-path target/release/fluxer-red.exe `
  --resource target/release/fluxer_red_blood.dll:fluxer_red_blood.dll `
  --icon crates/fluxer-red/assets/fluxer-red.ico --format win-zip,win-setup
