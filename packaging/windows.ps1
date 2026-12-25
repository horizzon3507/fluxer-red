# Builds the .zip and the installer in target\bundle. Needs `rune` (rune-cli) in the PATH.
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot)

cargo build --release --locked -p fluxo
rune bundle -p fluxo --bin-path target/release/fluxo.exe `
  --resource target/release/fluxo_blood.dll:fluxo_blood.dll `
  --icon crates/fluxo/assets/fluxo.ico --format win-zip,win-setup
