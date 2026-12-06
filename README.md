# mi-cliente-wattpad

Cliente de escritorio no oficial de Wattpad, desarrollado en Rust y Slint. Puede compilarse de forma nativa para Linux y Windows 10/11. El lector presenta HTML con litehtml y Cairo; las historias y el progreso se guardan localmente, y las descargas se cifran.

## Funciones

- Explorar y buscar historias, consultar la biblioteca y el perfil.
- Descargar historias para lectura sin conexión y guardar el progreso.
- Mantener la sesión y recibir avisos de cambios cuando el sistema tenga soporte para notificaciones.
- Escribir borradores locales.

## Requisitos comunes

- Rust estable con Cargo.
- Dependencias nativas de Cairo y GLib. En Windows se instalan con vcpkg para MSVC; en Linux, con el gestor de paquetes de la distribución.
- Conexión a Internet para consultar Wattpad y descargar historias.

## Linux

En Arch Linux y derivadas:

```sh
sudo pacman -S --needed rustup base-devel pkgconf openssl cairo glib2 fontconfig freetype2
rustup default stable
cargo build --release
```

En Debian/Ubuntu:

```sh
sudo apt update
sudo apt install -y build-essential pkg-config libssl-dev libcairo2-dev libglib2.0-dev libfontconfig1-dev libfreetype-dev
cargo build --release
```

El binario se genera en `target/release/mi-cliente-wattpad`.

## Windows 10/11 (x64, MSVC)

Compila directamente en Windows desde **Developer PowerShell for Visual Studio 2022**. Instala Rust estable para el target MSVC, Visual Studio 2022 Build Tools con la carga de trabajo **Desktop development with C++**, Git, CMake y Ninja. Instala vcpkg, inicialízalo con `bootstrap-vcpkg.bat` e instala Cairo y sus dependencias para el mismo triplet MSVC:

```powershell
git clone https://github.com/microsoft/vcpkg.git C:\vcpkg
cd C:\vcpkg
.\bootstrap-vcpkg.bat
.\vcpkg.exe install glib cairo fontconfig freetype pkgconf --triplet x64-windows
```

Desde la raíz del repositorio, en esa misma ventana de Developer PowerShell:

```powershell
$env:VCPKG_ROOT = 'C:\vcpkg'
Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass
./build_windows.ps1
```

El script configura `pkgconf` y los archivos `.pc` de vcpkg, limpia el target y ejecuta `cargo build --release --target x86_64-pc-windows-msvc`. El resultado es `target\x86_64-pc-windows-msvc\release\mi-cliente-wattpad.exe`. No se usa `cargo xwin`: en Windows la compilación es nativa y vcpkg usa las herramientas MSVC instaladas.

Para iniciar el programa desde PowerShell, asegúrate de incluir `C:\vcpkg\installed\x64-windows\bin` en `PATH`. Para distribuirlo, incluye junto al `.exe` las DLL requeridas de esa carpeta. La lista concreta varía por versión; revisa el ejecutable con Dependencies en Windows. No mezcles bibliotecas MinGW con el target MSVC.

Los pasos detallados están en [BUILD_WINDOWS.md](BUILD_WINDOWS.md).

## Ejecutar

En Linux:

```sh
./target/release/mi-cliente-wattpad
```

En Windows, ejecuta `target\x86_64-pc-windows-msvc\release\mi-cliente-wattpad.exe` desde una terminal donde estén disponibles las DLL de vcpkg.

## Datos locales y privacidad

La aplicación almacena sesión, caché, descargas y progreso en el directorio de datos del usuario. Las historias descargadas se cifran localmente con ChaCha20-Poly1305. Este cifrado protege los archivos guardados en disco, pero no es un DRM invulnerable.

## Aviso

Este proyecto no está afiliado ni respaldado por Wattpad. Usa endpoints internos que pueden cambiar y dejar de funcionar. Respeta los términos de servicio de la plataforma y los derechos de autor de los escritores.
