use font_kit::source::SystemSource;
use scraper::{Html, Node, Selector};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReaderPrefs {
    pub font_size: u32,
    pub theme: String,
    pub font_family: String,
    pub alignment: String,
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        Self {
            font_size: 16,
            theme: "theme-light".into(),
            font_family: "sans-serif".into(),
            alignment: "left".into(),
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
    normalizar_preferencias(prefs, is_dark_mode)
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
    let families = familias_tipograficas_instaladas();
    if !families.iter().any(|family| family == &prefs.font_family) {
        let aliases: &[&str] = match prefs.font_family.as_str() {
            "serif" => &["Noto Serif", "DejaVu Serif", "Liberation Serif"],
            "monospace" => &["DejaVu Sans Mono", "Noto Sans Mono", "Liberation Mono"],
            _ => &["Noto Sans", "DejaVu Sans", "Liberation Sans"],
        };
        prefs.font_family = aliases
            .iter()
            .find_map(|alias| {
                families
                    .iter()
                    .find(|family| family.as_str() == *alias)
                    .cloned()
            })
            .or_else(|| families.first().cloned())
            .unwrap_or_else(|| "sans-serif".into());
    }
    prefs.alignment = if prefs.alignment == "justify" {
        "justify".into()
    } else {
        "left".into()
    };
    prefs
}

pub fn familias_tipograficas_instaladas() -> Vec<String> {
    let mut families = SystemSource::new().all_families().unwrap_or_default();
    families.retain(|name| !name.trim().is_empty());
    families.sort_by_key(|name| name.to_lowercase());
    families.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    if families.is_empty() {
        families.extend(["sans-serif".into(), "serif".into(), "monospace".into()]);
    }
    families
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentBlock {
    pub kind: i32, // 0 text, 1 image, 2 heading, 3 YouTube preview
    pub text: String,
    pub image_url: String,
    pub link_url: String,
    pub alignment: i32, // -1 preference, 0 justify, 1 center, 2 right
    pub runs: Vec<InlineRun>,
}

/// Convierte HTML de capítulo en bloques simples para renderizarlos con controles nativos.
pub fn bloques_capitulo(html: &str) -> Vec<ContentBlock> {
    let fragment = Html::parse_document(html);
    let selector = Selector::parse(
        "p,h1,h2,h3,h4,h5,h6,blockquote,li,center,img,iframe,video,a[href],div[style]",
    )
    .unwrap();
    let mut blocks = Vec::new();
    for element in fragment.select(&selector) {
        let tag = element.value().name();
        if tag == "a" {
            if let Some((url, thumbnail)) = element.value().attr("href").and_then(youtube_url) {
                blocks.push(ContentBlock {
                    kind: 3,
                    text: "Reproducir video de YouTube".into(),
                    image_url: thumbnail,
                    link_url: url,
                    alignment: 1,
                    runs: Vec::new(),
                });
            }
            continue;
        }
        if matches!(tag, "iframe" | "video") {
            let source = element
                .value()
                .attr("src")
                .or_else(|| element.value().attr("data-src"))
                .unwrap_or("");
            let video_url = youtube_url(source);
            if let Some((url, thumbnail)) = video_url {
                blocks.push(ContentBlock {
                    kind: 3,
                    text: "Reproducir video de YouTube".into(),
                    image_url: thumbnail,
                    link_url: url,
                    alignment: 1,
                    runs: Vec::new(),
                });
            } else if tag == "video" {
                if let Some(poster) = element.value().attr("poster") {
                    blocks.push(ContentBlock {
                        kind: 1,
                        text: String::new(),
                        image_url: poster.to_string(),
                        link_url: String::new(),
                        alignment: 0,
                        runs: Vec::new(),
                    });
                }
            }
            continue;
        }
        if tag == "img" {
            let srcset = element
                .value()
                .attr("data-srcset")
                .or_else(|| element.value().attr("srcset"));
            let url = srcset
                .and_then(ultima_srcset_url)
                .or_else(|| element.value().attr("data-src").map(str::to_string))
                .or_else(|| element.value().attr("data-original").map(str::to_string))
                .or_else(|| element.value().attr("src").map(str::to_string))
                .unwrap_or_default();
            if !url.trim().is_empty() {
                let url = normalizar_url(&url);
                let alt = element.value().attr("alt").unwrap_or("").trim().to_string();
                blocks.push(ContentBlock {
                    kind: 1,
                    text: alt,
                    image_url: url,
                    link_url: String::new(),
                    alignment: 0,
                    runs: Vec::new(),
                });
            }
            continue;
        }
        if tag == "div" {
            if let Some(url) = element.value().attr("style").and_then(css_background_url) {
                blocks.push(ContentBlock {
                    kind: 1,
                    text: String::new(),
                    image_url: normalizar_url(&url),
                    link_url: String::new(),
                    alignment: 0,
                    runs: Vec::new(),
                });
            }
            continue;
        }
        let mut runs = Vec::<InlineRun>::new();
        let mut inline_videos = Vec::new();
        for node in element.descendants() {
            match node.value() {
                Node::Text(text) => {
                    let inside_youtube_link = node.ancestors().any(|ancestor| {
                        matches!(ancestor.value(), Node::Element(e) if e.name() == "a" && e.attr("href").and_then(youtube_url).is_some())
                    });
                    if inside_youtube_link {
                        continue;
                    }
                    let value = text.to_string();
                    let bold = node.ancestors().any(|ancestor| matches!(ancestor.value(), Node::Element(e) if matches!(e.name(), "b" | "strong") || e.attr("style").is_some_and(style_is_bold)));
                    let italic = node.ancestors().any(|ancestor| matches!(ancestor.value(), Node::Element(e) if matches!(e.name(), "i" | "em") || e.attr("style").is_some_and(style_is_italic)));
                    let cleaned = value
                        .split_whitespace()
                        .filter_map(|word| {
                            let candidate =
                                word.trim_matches(|c: char| "()[]{}<>,.;!?\"'".contains(c));
                            if let Some((url, thumbnail)) = youtube_url(candidate) {
                                inline_videos.push((url, thumbnail));
                                None
                            } else {
                                Some(word)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    agregar_runs(&mut runs, &cleaned, bold, italic);
                }
                Node::Element(tag) if tag.name() == "br" => {
                    if let Some(last) = runs.last_mut() {
                        last.text.push('\n');
                    } else {
                        runs.push(InlineRun {
                            text: "\n".into(),
                            bold: false,
                            italic: false,
                        });
                    }
                }
                _ => {}
            }
        }
        let text = runs
            .iter()
            .map(|r| r.text.as_str())
            .collect::<String>()
            .trim()
            .to_string();
        if text.is_empty() && inline_videos.is_empty() {
            continue;
        }
        let kind = if tag.starts_with('h') { 2 } else { 0 };
        let style = element
            .value()
            .attr("style")
            .unwrap_or("")
            .to_ascii_lowercase()
            .replace(' ', "");
        let align = element
            .value()
            .attr("align")
            .unwrap_or("")
            .to_ascii_lowercase();
        let alignment = if kind == 2
            || tag == "center"
            || align == "center"
            || style.contains("text-align:center")
        {
            1
        } else if align == "right" || style.contains("text-align:right") {
            2
        } else if align == "justify" || style.contains("text-align:justify") {
            0
        } else {
            -1
        };
        if !text.is_empty() {
            blocks.push(ContentBlock {
                kind,
                text,
                image_url: String::new(),
                link_url: String::new(),
                alignment,
                runs,
            });
        }
        for (url, thumbnail) in inline_videos {
            blocks.push(ContentBlock {
                kind: 3,
                text: "Reproducir video de YouTube".into(),
                image_url: thumbnail,
                link_url: url,
                alignment: 1,
                runs: Vec::new(),
            });
        }
    }
    if blocks.is_empty() {
        let text = fragment
            .root_element()
            .text()
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !text.is_empty() {
            blocks.push(ContentBlock {
                kind: 0,
                text: text.clone(),
                image_url: String::new(),
                link_url: String::new(),
                alignment: -1,
                runs: vec![InlineRun {
                    text,
                    bold: false,
                    italic: false,
                }],
            });
        }
    }
    blocks
}

fn agregar_runs(runs: &mut Vec<InlineRun>, text: &str, bold: bool, italic: bool) {
    let words = text.split_whitespace().collect::<Vec<_>>();
    if text.chars().next().is_some_and(char::is_whitespace) {
        if let Some(last) = runs.last_mut() {
            if !last.text.ends_with([' ', '\n']) {
                last.text.push(' ');
            }
        }
    }
    for (index, word) in words.iter().enumerate() {
        let punctuation = word.chars().all(|c| !c.is_alphanumeric());
        if punctuation && !runs.is_empty() {
            runs.last_mut().unwrap().text.push_str(word);
        } else {
            runs.push(InlineRun {
                text: (*word).to_string(),
                bold,
                italic,
            });
        }
        if index + 1 < words.len() {
            runs.last_mut().unwrap().text.push(' ');
        }
    }
}

fn normalizar_url(url: &str) -> String {
    if let Some(rest) = url.trim().strip_prefix("//") {
        format!("https://{rest}")
    } else {
        url.trim().to_string()
    }
}

fn ultima_srcset_url(srcset: &str) -> Option<String> {
    srcset
        .split(',')
        .filter_map(|item| item.split_whitespace().next())
        .last()
        .map(str::to_string)
}

fn style_is_bold(style: &str) -> bool {
    style.split(';').any(|declaration| {
        declaration.split_once(':').is_some_and(|(name, value)| {
            name.trim().eq_ignore_ascii_case("font-weight")
                && (value.trim().eq_ignore_ascii_case("bold")
                    || value
                        .trim()
                        .parse::<u16>()
                        .is_ok_and(|weight| weight >= 600))
        })
    })
}

fn style_is_italic(style: &str) -> bool {
    style.split(';').any(|declaration| {
        declaration.split_once(':').is_some_and(|(name, value)| {
            name.trim().eq_ignore_ascii_case("font-style")
                && matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "italic" | "oblique"
                )
        })
    })
}

fn css_background_url(style: &str) -> Option<String> {
    let start = style.to_ascii_lowercase().find("url(")? + 4;
    let value = style[start..]
        .split_once(')')?
        .0
        .trim()
        .trim_matches(['\'', '"']);
    (!value.is_empty()).then(|| value.to_string())
}

fn youtube_url(source: &str) -> Option<(String, String)> {
    let source = normalizar_url(source);
    let lower = source.to_ascii_lowercase();
    let id = if lower.contains("youtu.be/") {
        source
            .split("youtu.be/")
            .nth(1)?
            .split(['?', '&', '/'])
            .next()?
    } else if lower.contains("youtube.com/") || lower.contains("youtube-nocookie.com/") {
        if let Some(id) = source.split("/embed/").nth(1) {
            id.split(['?', '&', '/']).next()?
        } else if let Some(id) = source.split("/shorts/").nth(1) {
            id.split(['?', '&', '/']).next()?
        } else if let Some(id) = source.split("v=").nth(1) {
            id.split(['&', '#']).next()?
        } else {
            return None;
        }
    } else {
        return None;
    };
    if id.is_empty() {
        return None;
    }
    Some((
        format!("https://www.youtube.com/watch?v={id}"),
        format!("https://img.youtube.com/vi/{id}/hqdefault.jpg"),
    ))
}

pub fn html_capitulo_con_titulo(titulo: &str, html: &str) -> String {
    if titulo.trim().is_empty() {
        html.to_string()
    } else {
        format!("<h1>{}</h1>{}", escapar_html(titulo), html)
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
    fn preferencias_persisten_en_xdg() {
        let _lock = XDG_TEST_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("wattpad-reader-{}", std::process::id()));
        let _guard = XdgGuard::set(&dir);
        let font_family = familias_tipograficas_instaladas()
            .into_iter()
            .next()
            .unwrap_or_else(|| "sans-serif".into());
        let prefs = ReaderPrefs {
            font_size: 22,
            theme: "theme-sepia".into(),
            font_family,
            alignment: "justify".into(),
        };
        guardar_preferencias_lector(&prefs);
        assert_eq!(cargar_preferencias_lector(false), prefs);
        let _ = fs::remove_dir_all(dir);
    }
}
