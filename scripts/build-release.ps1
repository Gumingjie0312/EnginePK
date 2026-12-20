$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    if ($cargo) {
        $cargoExe = $cargo.Source
    } else {
        $localCargo = Join-Path $root '.tools\cargo\bin\cargo.exe'
        if (-not (Test-Path -LiteralPath $localCargo)) {
            throw 'cargo was not found. Install the Rust toolchain and add it to PATH.'
        }
        $cargoExe = $localCargo
        $env:CARGO_HOME = Join-Path $root '.tools\cargo'
        $env:RUSTUP_HOME = Join-Path $root '.tools\rustup'
        $env:PATH = (Join-Path $root '.tools\cargo\bin') + ';' + $env:PATH
    }
    $localMingw = Join-Path $root '.tools\msys-mingw\mingw64\bin'
    if (Test-Path -LiteralPath (Join-Path $localMingw 'gcc.exe')) {
        $env:PATH = $localMingw + ';' + $env:PATH
    }
    Write-Host 'Building release binaries (enginepk.exe + enginepk-gui.exe)...'
    & $cargoExe build --release --bins --color never 2>&1 | ForEach-Object { Write-Host $_ }
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
    Write-Host 'Build completed.'
} finally {
    Pop-Location
}
