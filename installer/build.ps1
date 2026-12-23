# Builds WindUp and its editor, then their installer: target\installer\WindUp-Setup-<version>.exe
#
# Needs Inno Setup 6.6 or later: winget install JRSoftware.InnoSetup
param(
    # ISCC.exe, when it is not where Inno Setup installs it.
    [string]$Compiler
)

$ErrorActionPreference = "Stop"

if (-not $Compiler) {
    $folders = "$env:LOCALAPPDATA\Programs", ${env:ProgramFiles(x86)}, $env:ProgramFiles
    $Compiler = $folders |
        ForEach-Object { "$_\Inno Setup 7\ISCC.exe"; "$_\Inno Setup 6\ISCC.exe" } |
        Where-Object { Test-Path $_ } |
        Select-Object -First 1
    if (-not $Compiler) {
        throw "Inno Setup is missing: winget install JRSoftware.InnoSetup"
    }
}

# From the root: cargo reads `.cargo\config.toml` from the current folder.
Push-Location (Split-Path $PSScriptRoot)
try {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    & $Compiler /Q installer\windup.iss
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
    Get-ChildItem target\installer\*.exe | Sort-Object LastWriteTime | Select-Object -Last 1 -ExpandProperty FullName
} finally {
    Pop-Location
}
