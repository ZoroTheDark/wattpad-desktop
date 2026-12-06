use std::path::PathBuf;

const APP_DIR: &str = "mi-cliente-wattpad";

/// Devuelve el directorio persistente de datos de la aplicación y procura crearlo.
pub fn data_dir() -> PathBuf {
    let base = platform_data_dir();
    if let Err(error) = std::fs::create_dir_all(&base) {
        eprintln!(
            "No se pudo crear el directorio de datos {}: {error}",
            base.display()
        );
    }
    base
}

#[cfg(target_os = "windows")]
fn platform_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .map(|home| home.join("AppData").join("Roaming"))
                .unwrap_or_else(std::env::temp_dir)
        })
        .join(APP_DIR)
}

#[cfg(not(target_os = "windows"))]
fn platform_data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .map(|home| home.join(".local").join("share"))
        })
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR)
}
