$ErrorActionPreference = 'Stop'

if (-not $env:VCPKG_ROOT) {
    $env:VCPKG_ROOT = 'C:\vcpkg'
}

$targetTriplet = 'x64-windows'
$pkgconf = Join-Path $env:VCPKG_ROOT "installed\$targetTriplet\tools\pkgconf\pkgconf.exe"
$pkgconfigDirectory = Join-Path $env:VCPKG_ROOT "installed\$targetTriplet\lib\pkgconfig"
$runtimeDirectory = Join-Path $env:VCPKG_ROOT "installed\$targetTriplet\bin"

if (-not (Test-Path $pkgconf -PathType Leaf)) {
    throw "No se encontró pkgconf en '$pkgconf'. Instala las dependencias indicadas en BUILD_WINDOWS.md."
}
if (-not (Test-Path $pkgconfigDirectory -PathType Container)) {
    throw "No se encontró el directorio pkgconfig de vcpkg: '$pkgconfigDirectory'."
}

$env:PKG_CONFIG = $pkgconf
$env:PKG_CONFIG_PATH = $pkgconfigDirectory
$env:PATH = "$runtimeDirectory;$env:PATH"

Push-Location $PSScriptRoot
try {
    cargo clean --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) {
        throw 'cargo clean terminó con error.'
    }

    cargo build --release --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) {
        throw 'La compilación de Windows terminó con error.'
    }
}
finally {
    Pop-Location
}
