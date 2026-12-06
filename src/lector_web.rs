use image::RgbaImage;
use litehtml::{pixbuf::PixbufContainer, Document, DrawContext};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReaderPrefs {
    pub font_size: u32,
    pub theme: String,
    pub font_family: String,
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        Self {
            font_size: 16,
            theme: "theme-light".into(),
            font_family: "sans-serif".into(),
        }
    }
}

fn reader_prefs_path() -> PathBuf {
    crate::paths::data_dir().join("reader_prefs.json")
}

pub fn cargar_preferencias_lector(is_dark_mode: bool) -> ReaderPrefs {
    let path = reader_prefs_path();
    let legacy_path = PathBuf::from("reader_prefs.json");
    if !path.exists() && legacy_path.exists() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(&legacy_path, &path).is_err() {
            let _ = fs::copy(&legacy_path, &path);
        }
    }
    if let Ok(json) = fs::read_to_string(path) {
        if let Ok(prefs) = serde_json::from_str::<ReaderPrefs>(&json) {
            return normalizar_preferencias(prefs, is_dark_mode);
        }
    }
    let mut prefs = ReaderPrefs::default();
    if is_dark_mode {
        prefs.theme = "theme-dark".into();
    }
    prefs
}

pub fn guardar_preferencias_lector(prefs: &ReaderPrefs) {
    let prefs = normalizar_preferencias(prefs.clone(), false);
    let path = reader_prefs_path();
    if let Some(parent) = path.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            eprintln!("No se pudo crear el directorio de preferencias del lector: {err}");
            return;
        }
    }
    match serde_json::to_vec_pretty(&prefs) {
        Ok(json) => {
            if let Err(err) = fs::write(path, json) {
                eprintln!("No se pudieron guardar las preferencias del lector: {err}");
            }
        }
        Err(err) => eprintln!("No se pudieron serializar las preferencias del lector: {err}"),
    }
}

fn normalizar_preferencias(mut prefs: ReaderPrefs, is_dark: bool) -> ReaderPrefs {
    prefs.font_size = prefs.font_size.clamp(12, 36);
    if !matches!(
        prefs.theme.as_str(),
        "theme-light" | "theme-sepia" | "theme-dark"
    ) {
        prefs.theme = if is_dark { "theme-dark" } else { "theme-light" }.into();
    }
    if !matches!(
        prefs.font_family.as_str(),
        "sans-serif" | "serif" | "monospace"
    ) {
        prefs.font_family = "sans-serif".into();
    }
    prefs
}

fn extraer_contenido(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    if let Some(start_tag) = lower.find("<body") {
        if let Some(open_end) = lower[start_tag..].find('>') {
            let start = start_tag + open_end + 1;
            if let Some(end) = lower[start..].find("</body>") {
                return &html[start..start + end];
            }
        }
    }
    html
}

fn html_con_preferencias(html: &str, prefs: &ReaderPrefs) -> String {
    let prefs = normalizar_preferencias(prefs.clone(), false);
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>html,body{{margin:0;min-height:100%;}} body{{box-sizing:border-box;width:800px;padding:32px 40px 48px;font-family:{font};font-size:{size}px;line-height:1.65;overflow-wrap:break-word}} body.theme-light{{background:#fff;color:#000}} body.theme-sepia{{background:#f4ecd8;color:#5b4636}} body.theme-dark{{background:#121212;color:#e0e0e0}} body.theme-light a{{color:#0645ad}} body.theme-sepia a{{color:#805a36}} body.theme-dark a{{color:#66b2ff}} p{{margin:0 0 1.1em}} img{{max-width:100%;height:auto}}</style></head><body class=\"{theme}\">{content}</body></html>",
        font = prefs.font_family,
        size = prefs.font_size,
        theme = prefs.theme,
        content = extraer_contenido(html),
    )
}

/// Renderiza un fragmento de capítulo a una imagen RGBA para Slint.
pub fn renderizar_capitulo(html: &str, prefs: &ReaderPrefs) -> Result<slint::Image, String> {
    const WIDTH: u32 = 800;
    const INITIAL_HEIGHT: u32 = 1024;
    const MAX_HEIGHT: u32 = 16_000;

    let documento_html = html_con_preferencias(html, prefs);
    let mut measure_container = PixbufContainer::new(WIDTH, INITIAL_HEIGHT);
    let mut measured_document =
        Document::from_html(&documento_html, &mut measure_container, None, None)
            .map_err(|err| format!("No se pudo analizar el HTML del capítulo: {err}"))?;
    let _ = measured_document.render(WIDTH as f32);
    let height = (measured_document.height().ceil() as u32)
        .saturating_add(8)
        .clamp(1, MAX_HEIGHT);
    drop(measured_document);
    drop(measure_container);

    let mut container = PixbufContainer::new(WIDTH, height);
    let mut document = Document::from_html(&documento_html, &mut container, None, None)
        .map_err(|err| format!("No se pudo analizar el HTML del capítulo: {err}"))?;
    let _ = document.render(WIDTH as f32);
    document.draw(DrawContext::default(), 0.0, 0.0, None);
    drop(document);

    // Cairo compone la superficie de litehtml; image normaliza el buffer al RGBA de Slint.
    let mut cairo_argb = vec![0u8; (WIDTH * height * 4) as usize];
    for (source, target) in container
        .pixels()
        .chunks_exact(4)
        .zip(cairo_argb.chunks_exact_mut(4))
    {
        let (r, g, b, a) = (source[0], source[1], source[2], source[3]);
        target.copy_from_slice(&u32::from_be_bytes([a, r, g, b]).to_ne_bytes());
    }
    let mut cairo_surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, WIDTH as i32, height as i32)
            .map_err(|err| format!("No se pudo crear la superficie Cairo: {err}"))?;
    let source_surface = cairo::ImageSurface::create_for_data(
        cairo_argb,
        cairo::Format::ARgb32,
        WIDTH as i32,
        height as i32,
        (WIDTH * 4) as i32,
    )
    .map_err(|err| format!("No se pudo preparar el buffer Cairo: {err}"))?;
    let context = cairo::Context::new(&cairo_surface)
        .map_err(|err| format!("No se pudo crear el contexto Cairo: {err}"))?;
    context
        .set_source_surface(&source_surface, 0.0, 0.0)
        .map_err(|err| format!("No se pudo componer el capítulo: {err}"))?;
    context
        .paint()
        .map_err(|err| format!("No se pudo dibujar el capítulo: {err}"))?;
    drop(context);
    drop(source_surface);
    cairo_surface.flush();

    let stride = cairo_surface.stride() as usize;
    let data = cairo_surface
        .data()
        .map_err(|err| format!("No se pudo leer el buffer Cairo: {err}"))?;
    let mut rgba_bytes = Vec::with_capacity((WIDTH * height * 4) as usize);
    for row in data.chunks(stride).take(height as usize) {
        for pixel in row.chunks_exact(4).take(WIDTH as usize) {
            let argb = u32::from_ne_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]).to_be_bytes();
            rgba_bytes.extend_from_slice(&[argb[1], argb[2], argb[3], argb[0]]);
        }
    }
    let image = RgbaImage::from_raw(WIDTH, height, rgba_bytes)
        .ok_or_else(|| "El buffer renderizado tiene dimensiones inválidas".to_string())?;
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        image.as_raw(),
        WIDTH,
        height,
    );
    Ok(slint::Image::from_rgba8(buffer))
}

pub fn html_capitulo_con_titulo(titulo: &str, html: &str) -> String {
    if titulo.trim().is_empty() {
        extraer_contenido(html).to_string()
    } else {
        format!(
            "<h1>{}</h1>{}",
            escapar_html(titulo),
            extraer_contenido(html)
        )
    }
}

fn escapar_html(texto: &str) -> String {
    texto
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static XDG_TEST_LOCK: Mutex<()> = Mutex::new(());
    struct XdgGuard(Option<std::ffi::OsString>);
    impl XdgGuard {
        fn set(path: &std::path::Path) -> Self {
            let old = std::env::var_os("XDG_DATA_HOME");
            std::env::set_var("XDG_DATA_HOME", path);
            Self(old)
        }
    }
    impl Drop for XdgGuard {
        fn drop(&mut self) {
            if let Some(value) = self.0.take() {
                std::env::set_var("XDG_DATA_HOME", value);
            } else {
                std::env::remove_var("XDG_DATA_HOME");
            }
        }
    }

    #[test]
    fn renderizar_capitulo_devuelve_imagen() {
        let image = renderizar_capitulo("<p>Hola</p>", &ReaderPrefs::default()).unwrap();
        assert!(image.size().width > 0);
        assert!(image.size().height > 0);
    }

    #[test]
    fn preferencias_persisten_en_xdg() {
        let _lock = XDG_TEST_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("wattpad-reader-{}", std::process::id()));
        let _guard = XdgGuard::set(&dir);
        let prefs = ReaderPrefs {
            font_size: 22,
            theme: "theme-sepia".into(),
            font_family: "serif".into(),
        };
        guardar_preferencias_lector(&prefs);
        assert_eq!(cargar_preferencias_lector(false), prefs);
        let _ = fs::remove_dir_all(dir);
    }
}
