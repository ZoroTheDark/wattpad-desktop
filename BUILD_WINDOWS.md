# Compilar para Windows 10/11

La forma prevista de compilar Windows es una compilación nativa x64 con MSVC desde Windows. No uses `cargo xwin` ni bibliotecas MinGW: `x64-windows` de vcpkg necesita Visual Studio y entrega bibliotecas compatibles con MSVC.

## 1. Instalar herramientas

Instala:

- Rust estable para `x86_64-pc-windows-msvc` (el instalador de Rust para Windows normalmente ofrece esta opción).
- Visual Studio 2022 o Build Tools con la carga **Desktop development with C++**, incluido Windows SDK.
- Git, CMake y Ninja.

Abre **Developer PowerShell for Visual Studio 2022** para que `cl.exe`, el enlazador y el Windows SDK estén configurados en el entorno.

## 2. Instalar dependencias MSVC con vcpkg

En Developer PowerShell, instala e inicializa vcpkg (omite el clon si ya tienes el repositorio):

```powershell
git clone https://github.com/microsoft/vcpkg.git C:\vcpkg
cd C:\vcpkg
.\bootstrap-vcpkg.bat
```

Instala GLib, Cairo, Fontconfig, FreeType y pkgconf para x64 MSVC:

```powershell
.\vcpkg.exe install glib cairo fontconfig freetype pkgconf --triplet x64-windows
```

`pkgconf` proporciona el ejecutable que consulta los archivos `.pc` de las bibliotecas. La instalación de vcpkg también añade las dependencias transitivas necesarias, como pixman, libpng, zlib, libffi y expat.

## 3. Compilar

Desde la raíz del repositorio, en Developer PowerShell:

```powershell
$env:VCPKG_ROOT = 'C:\vcpkg'
Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass
./build_windows.ps1
```

El script selecciona `pkgconf.exe` y los `.pc` del triplet Windows, elimina artefactos anteriores del target y ejecuta una compilación release. El ejecutable queda en:

```text
target\x86_64-pc-windows-msvc\release\mi-cliente-wattpad.exe
```

También puedes ejecutar los comandos manualmente desde la misma consola:

```powershell
$env:VCPKG_ROOT = 'C:\vcpkg'
$env:PKG_CONFIG = "$env:VCPKG_ROOT\installed\x64-windows\tools\pkgconf\pkgconf.exe"
$env:PKG_CONFIG_PATH = "$env:VCPKG_ROOT\installed\x64-windows\lib\pkgconfig"
cargo clean --target x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
```

No configures `PKG_CONFIG_SYSROOT_DIR` para esta compilación nativa: no se está cruzando desde Linux y vcpkg ya proporciona rutas Windows. Si Cargo indica que falta una biblioteca, instala el port correspondiente con `--triplet x64-windows` y vuelve a compilar.

## 4. Ejecutar y distribuir

Para ejecutar desde Developer PowerShell, añade las DLL de vcpkg al `PATH` de esa sesión:

```powershell
$env:PATH = "$env:VCPKG_ROOT\installed\x64-windows\bin;$env:PATH"
& .\target\x86_64-pc-windows-msvc\release\mi-cliente-wattpad.exe
```

Para distribuir la aplicación, coloca junto al `.exe` las DLL requeridas desde `installed\x64-windows\bin`. Según las dependencias activas, pueden incluir DLL de GLib (`glib-2.0-0.dll`, `gobject-2.0-0.dll`, `gio-2.0-0.dll`), Cairo (`cairo.dll`), Fontconfig, FreeType y sus dependencias como pixman, libpng, zlib, libffi e iconv. Verifica las dependencias exactas del `.exe` con la herramienta Dependencies en Windows; los nombres pueden variar entre versiones de vcpkg. No distribuyas DLL de MinGW junto a un binario MSVC.

## Compilar para Linux

La compilación Linux es nativa y no requiere vcpkg. Instala Cairo, GLib, Fontconfig, FreeType, `pkg-config`/`pkgconf`, OpenSSL y el toolchain C/C++ desde el gestor de paquetes de tu distribución; después ejecuta `cargo build --release`. El README incluye comandos para Arch Linux y Debian/Ubuntu.
