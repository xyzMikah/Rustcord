# Builds Rustcord, then the installer that carries it, and puts the
# installer in dist\ for a GitHub release.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    # Keep this PC's folder names out of the released files. This replaces the
    # flags in .cargo\config.toml, so crt-static is repeated here.
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        '-Ctarget-feature=+crt-static'
        "--remap-path-prefix=$env:USERPROFILE=home"
        "--remap-path-prefix=$cargoHome=cargo"
        "--remap-path-prefix=$root=rustcord"
    ) -join [char]0x1f
    # Rustcord first: the installer embeds what this builds.
    cargo build --release --workspace --exclude rustcord-installer
    if ($LASTEXITCODE -ne 0) { throw 'building Rustcord failed' }
    cargo build --release -p rustcord-installer
    if ($LASTEXITCODE -ne 0) { throw 'building the installer failed' }
    $installer = Join-Path $root 'target\release\RustcordInstaller.exe'
    if ((Get-Item $installer).Length -lt 2MB) { throw 'the installer came out without Rustcord in it' }
    $dist = Join-Path $root 'dist'
    Remove-Item $dist -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $dist | Out-Null
    Copy-Item $installer $dist
    # The old download address on the website keeps working, always the newest.
    Copy-Item $installer (Join-Path $root 'docs')
    Get-ChildItem $dist | Format-Table Name, Length
    Write-Host 'Upload dist\RustcordInstaller.exe to a new GitHub release; the website always downloads the latest one.'
} finally {
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    Pop-Location
}
