// src/main.rs
mod api;
mod crypto;
mod db;
mod lector_web;
mod notifier;
mod paths;
mod sesion;
mod state;

use async_compat::Compat;
use slint::{ComponentHandle, Model};
use state::AppState;
use std::sync::{Arc, Mutex};
use wp_mini::WattpadClient;

slint::include_modules!();

fn actualizar_capitulo_en_ui(app: &AppWindow, state: &AppState) {
    let total = state.opened_chapters.len();
    app.set_reader_story_title(state.opened_story_title.clone().into());
    app.set_reader_total_chapters(total as i32);

    if let Some(chapter) = state.opened_chapters.get(state.current_chapter_index) {
        app.set_reader_chapter_index(state.current_chapter_index as i32);
        app.set_reader_chapter_id(chapter.id.clone().into());
        app.set_reader_comments(slint::ModelRc::default());
        app.set_reader_comments_error("".into());
        app.set_reader_comments_loading(false);
        app.set_reader_show_comments(false);
        app.set_reader_chapter_title(chapter.title.clone().into());
        let is_dark_mode = app.get_is_dark_mode();
        let reader_prefs = lector_web::cargar_preferencias_lector(is_dark_mode);
        app.set_reader_font_size(reader_prefs.font_size as i32);
        app.set_reader_font_family(reader_prefs.font_family.clone().into());
        app.set_reader_theme(reader_prefs.theme.clone().into());
        let html_capitulo = lector_web::html_capitulo_con_titulo(&chapter.title, &chapter.content);
        match lector_web::renderizar_capitulo(&html_capitulo, &reader_prefs) {
            Ok(image) => app.set_reader_image(image),
            Err(err) => {
                eprintln!("No se pudo renderizar el capítulo: {err}");
                app.set_reader_image(slint::Image::default());
                app.set_error_message("No se pudo renderizar este capítulo.".into());
            }
        }
        // Al cambiar de capítulo, reinicia el ScrollView al inicio del contenido.
        app.set_reader_scroll_reset_token(app.get_reader_scroll_reset_token().wrapping_add(1));
        app.set_is_reading(true);
        app.set_is_loading(false);
    }
}

async fn construir_items_biblioteca(historias: &[api::LibraryStory]) -> Vec<LibraryStoryItem> {
    let (downloaded_ids, progress): (
        std::collections::HashSet<String>,
        std::collections::HashMap<String, db::BibliotecaProgreso>,
    ) = tokio::task::spawn_blocking(|| {
        let Ok(conn) = db::inicializar_db() else {
            return (
                std::collections::HashSet::new(),
                std::collections::HashMap::new(),
            );
        };
        let Ok(locales) = db::cargar_historias_descargadas(&conn) else {
            return (
                std::collections::HashSet::new(),
                db::cargar_progreso_biblioteca(&conn).unwrap_or_default(),
            );
        };
        let downloaded = locales
            .into_iter()
            .filter(|s| db::historia_descargada(&conn, &s.id).unwrap_or(false))
            .map(|s| s.id)
            .collect();
        (
            downloaded,
            db::cargar_progreso_biblioteca(&conn).unwrap_or_default(),
        )
    })
    .await
    .unwrap_or_default();

    let mut ui_items = Vec::with_capacity(historias.len());
    for story in historias {
        let saved = progress.get(&story.id).cloned().unwrap_or_default();
        let downloaded = api::epub_descargado(&story.id) || downloaded_ids.contains(&story.id);
        let progress_state = match saved.chapter_index {
            None => 0,
            Some(index)
                if downloaded && saved.local_chapters > 0 && index + 1 >= saved.local_chapters =>
            {
                2
            }
            Some(_) => 1,
        };
        let progress_chapter = saved
            .chapter_index
            .map(|index| {
                match saved
                    .chapter_title
                    .as_deref()
                    .filter(|title| !title.trim().is_empty())
                {
                    Some(title) => format!("Capítulo {} guardado · {}", index + 1, title),
                    None => format!("Capítulo {} guardado", index + 1),
                }
            })
            .unwrap_or_default();
        let cover = api::descargar_imagen_cache(&story.cover_url, &format!("cover_{}", story.id))
            .await
            .and_then(|path| {
                slint::Image::load_from_path(&path)
                    .map_err(|error| {
                        eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                        error
                    })
                    .ok()
            })
            .unwrap_or_default();

        ui_items.push(LibraryStoryItem {
            id: story.id.clone().into(),
            title: story.title.clone().into(),
            author: story.author.clone().into(),
            author_username: story.author_username.clone().into(),
            cover,
            is_downloaded: downloaded,
            progress_chapter: progress_chapter.into(),
            progress_state,
            last_read_order: saved
                .last_read_order
                .clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        });
    }
    ui_items
}

fn filtrar_ordenar_biblioteca(
    items: &[LibraryStoryItem],
    query: &str,
    sort_mode: i32,
    filter_mode: i32,
) -> Vec<LibraryStoryItem> {
    let query = query.trim().to_lowercase();
    let mut result: Vec<_> = items
        .iter()
        .filter(|item| {
            let matches_query = query.is_empty()
                || item.title.to_string().to_lowercase().contains(&query)
                || item.author.to_string().to_lowercase().contains(&query);
            let matches_filter = match filter_mode {
                1 => item.progress_state == 1,
                2 => item.progress_state == 2,
                3 => item.progress_state == 0,
                _ => true,
            };
            matches_query && matches_filter
        })
        .cloned()
        .collect();
    match sort_mode {
        1 => result.sort_by_key(|item| item.title.to_string().to_lowercase()),
        2 => result.sort_by_key(|item| item.author.to_string().to_lowercase()),
        _ => result.sort_by(|a, b| b.last_read_order.cmp(&a.last_read_order)),
    }
    result
}

async fn cargar_perfil_publico_en_ui(
    app_weak: slint::Weak<AppWindow>,
    wp: Arc<WattpadClient>,
    username: String,
) {
    if let Some(app) = app_weak.upgrade() {
        app.set_is_loading(true);
        app.set_show_user_profile(true);
        app.set_show_details(false);
        app.set_error_message("".into());
    }
    match api::obtener_perfil_publico(&wp, &username).await {
        Ok(public_profile) => {
            let profile = public_profile.profile;
            let avatar = api::descargar_imagen_cache(
                &profile.avatar_url,
                &format!("user_avatar_{}", profile.username),
            )
            .await
            .and_then(|p| {
                slint::Image::load_from_path(&p)
                    .map_err(|error| {
                        eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                        error
                    })
                    .ok()
            })
            .unwrap_or_default();
            let background = api::descargar_imagen_cache(
                &profile.background_url,
                &format!("user_background_{}", profile.username),
            )
            .await
            .and_then(|p| {
                slint::Image::load_from_path(&p)
                    .map_err(|error| {
                        eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                        error
                    })
                    .ok()
            })
            .unwrap_or_default();
            let mut stories = Vec::with_capacity(public_profile.stories.len());
            for story in public_profile.stories {
                let cover = api::descargar_imagen_cache(
                    &story.cover_url,
                    &format!("user_story_{}", story.id),
                )
                .await
                .and_then(|p| {
                    slint::Image::load_from_path(&p)
                        .map_err(|error| {
                            eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                            error
                        })
                        .ok()
                })
                .unwrap_or_default();
                stories.push(ProfileStoryItem {
                    id: story.id.into(),
                    title: story.title.into(),
                    author: story.author.into(),
                    author_username: story.author_username.into(),
                    cover,
                    collection_name: "".into(),
                });
            }
            let mut reading_lists = Vec::with_capacity(public_profile.lists.len());
            for list in public_profile.lists {
                let mut list_stories = Vec::with_capacity(list.stories.len());
                for story in list.stories {
                    let cover = api::descargar_imagen_cache(
                        &story.cover_url,
                        &format!("user_list_story_{}", story.id),
                    )
                    .await
                    .and_then(|p| {
                        slint::Image::load_from_path(&p)
                            .map_err(|error| {
                                eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                                error
                            })
                            .ok()
                    })
                    .unwrap_or_default();
                    list_stories.push(ProfileStoryItem {
                        id: story.id.into(),
                        title: story.title.into(),
                        author: story.author.into(),
                        author_username: story.author_username.into(),
                        cover,
                        collection_name: list.name.clone().into(),
                    });
                }
                reading_lists.push(ProfileReadingListItem {
                    name: list.name.into(),
                    stories: slint::ModelRc::new(slint::VecModel::from(list_stories)),
                });
            }
            let mut followers = Vec::with_capacity(public_profile.followers.len());
            for user in public_profile.followers {
                let avatar = api::descargar_imagen_cache(
                    &user.avatar_url,
                    &format!("user_avatar_{}", user.username),
                )
                .await
                .and_then(|p| {
                    slint::Image::load_from_path(&p)
                        .map_err(|error| {
                            eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                            error
                        })
                        .ok()
                })
                .unwrap_or_default();
                followers.push(ProfileUserItem {
                    username: user.username.into(),
                    full_name: user.full_name.into(),
                    avatar,
                });
            }
            let mut following = Vec::with_capacity(public_profile.following.len());
            for user in public_profile.following {
                let avatar = api::descargar_imagen_cache(
                    &user.avatar_url,
                    &format!("user_avatar_{}", user.username),
                )
                .await
                .and_then(|p| {
                    slint::Image::load_from_path(&p)
                        .map_err(|error| {
                            eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                            error
                        })
                        .ok()
                })
                .unwrap_or_default();
                following.push(ProfileUserItem {
                    username: user.username.into(),
                    full_name: user.full_name.into(),
                    avatar,
                });
            }
            if let Some(app) = app_weak.upgrade() {
                app.set_viewed_profile_username(profile.username.into());
                app.set_viewed_profile_full_name(profile.full_name.into());
                app.set_viewed_profile_description(profile.description.into());
                app.set_viewed_profile_avatar(avatar);
                app.set_viewed_profile_background(background);
                app.set_viewed_profile_stories_count(
                    profile.stories_published.min(i32::MAX as u64) as i32,
                );
                app.set_viewed_profile_followers_count(
                    profile.followers.min(i32::MAX as u64) as i32
                );
                app.set_viewed_profile_following_count(
                    profile.following.min(i32::MAX as u64) as i32
                );
                app.set_viewed_profile_stories(slint::ModelRc::new(slint::VecModel::from(stories)));
                app.set_viewed_profile_followers(slint::ModelRc::new(slint::VecModel::from(
                    followers,
                )));
                app.set_viewed_profile_following(slint::ModelRc::new(slint::VecModel::from(
                    following,
                )));
                app.set_viewed_profile_lists(slint::ModelRc::new(slint::VecModel::from(
                    reading_lists,
                )));
                app.set_is_loading(false);
            }
        }
        Err(error) => {
            if let Some(app) = app_weak.upgrade() {
                app.set_error_message(error.into());
                app.set_is_loading(false);
            }
        }
    }
}

fn iniciar_carga_perfil_publico(
    app: slint::Weak<AppWindow>,
    wp: Arc<WattpadClient>,
    username: String,
) {
    slint::spawn_local(Compat::new(cargar_perfil_publico_en_ui(app, wp, username))).unwrap();
}

fn cargar_datos_usuario(
    app_weak: slint::Weak<AppWindow>,
    state_arc: Arc<Mutex<AppState>>,
    wp_client: Arc<WattpadClient>,
    library_items: Arc<Mutex<Vec<LibraryStoryItem>>>,
) {
    if let Some(app) = app_weak.upgrade() {
        app.set_is_loading(true);
        app.set_error_message("".into());
    }
    slint::spawn_local(Compat::new(async move {
        // 1. Cargar perfil de usuario
        match api::obtener_perfil(&wp_client).await {
            Ok(perfil) => {
                let avatar_path = api::descargar_imagen_cache(
                    &perfil.avatar_url,
                    &format!("avatar_{}", perfil.username),
                )
                .await;

                if let Ok(mut state) = state_arc.lock() {
                    state.username = perfil.username.clone();
                    state.user_profile = Some(perfil.clone());
                }

                if let Some(app) = app_weak.upgrade() {
                    app.set_current_username(perfil.username.into());
                    app.set_profile_full_name(perfil.full_name.into());
                    app.set_profile_followers(perfil.followers.min(i32::MAX as u64) as i32);
                    app.set_profile_following(perfil.following.min(i32::MAX as u64) as i32);
                    app.set_profile_stories_count(
                        perfil.stories_published.min(i32::MAX as u64) as i32
                    );
                    app.set_profile_description(perfil.description.into());
                    if let Some(path) = avatar_path {
                        if let Ok(img) = slint::Image::load_from_path(&path) {
                            app.set_profile_avatar(img);
                        }
                    }
                }
            }
            Err(err) => eprintln!("No se pudo cargar el perfil de usuario: {}", err),
        }

        // 2. Cargar destacados para Home y biblioteca del usuario (con fallback offline a SQLite)
        let destacados = api::obtener_destacados(&wp_client)
            .await
            .unwrap_or_default();
        let home_ui_items = construir_items_biblioteca(&destacados).await;
        if let Ok(mut state) = state_arc.lock() {
            state.home_stories = destacados;
        }
        if let Some(app) = app_weak.upgrade() {
            app.set_home_stories(slint::ModelRc::new(slint::VecModel::from(home_ui_items)));
        }

        let historias = match api::obtener_biblioteca(&wp_client).await {
            Ok(historias) => historias,
            Err(err) => {
                eprintln!("No se pudo cargar la biblioteca remota: {}", err);
                tokio::task::spawn_blocking(|| {
                    db::inicializar_db()
                        .and_then(|conn| db::cargar_historias_descargadas(&conn))
                        .unwrap_or_default()
                        .into_iter()
                        .map(|s| api::LibraryStory {
                            id: s.id,
                            title: s.title,
                            author: s.author,
                            author_username: String::new(),
                            cover_url: s.cover_url,
                        })
                        .collect()
                })
                .await
                .unwrap_or_default()
            }
        };

        let ui_items = construir_items_biblioteca(&historias).await;
        if let Ok(mut stored) = library_items.lock() {
            *stored = ui_items.clone();
        }
        if let Ok(mut state) = state_arc.lock() {
            state.library_stories = historias;
        }
        if let Some(app) = app_weak.upgrade() {
            let initial_items = filtrar_ordenar_biblioteca(&ui_items, "", 0, 0);
            app.set_library_stories(slint::ModelRc::new(slint::VecModel::from(initial_items)));
            app.set_is_loading(false);
        }
    }))
    .unwrap();
}

fn abrir_historia_para_lectura(
    app_weak: slint::Weak<AppWindow>,
    state_arc: Arc<Mutex<AppState>>,
    wp_opt: Option<Arc<WattpadClient>>,
    story_id: String,
    selected_chapter: Option<usize>,
    selected_chapter_id: Option<String>,
) {
    if let Some(app) = app_weak.upgrade() {
        app.set_is_loading(true);
        app.set_error_message("".into());
        app.set_current_story_is_in_library(false);
        app.set_current_story_progress_chapter(-1);
    }

    slint::spawn_local(Compat::new(async move {
        let (story_title, username, password) = state_arc
            .lock()
            .ok()
            .map(|s| {
                let title = s
                    .library_stories
                    .iter()
                    .chain(s.home_stories.iter())
                    .find(|st| st.id == story_id)
                    .map(|st| st.title.clone())
                    .unwrap_or_else(|| "Lectura".to_string());
                (title, s.username.clone(), s.password.clone())
            })
            .unwrap_or_else(|| ("Lectura".to_string(), String::new(), String::new()));

        let id_local = story_id.clone();
        let local_result = tokio::task::spawn_blocking(move || {
            if api::epub_descargado(&id_local) {
                let epub = api::leer_epub_desencriptado(&id_local, &username, &password)?;
                Ok(Some((epub.story.title, epub.chapters)))
            } else {
                let conn = db::inicializar_db()?;
                let chapters = db::cargar_capitulos_historia(&conn, &id_local)?;
                if chapters.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some((story_title, chapters)))
                }
            }
        })
        .await
        .map_err(|e| format!("Error interno al abrir historia local: {}", e))
        .and_then(|res| res);

        let final_result = match local_result {
            Ok(Some(data)) => Ok(data),
            Ok(None) => match wp_opt {
                Some(wp) => api::cargar_historia_para_lectura_api(&wp, &story_id).await,
                None => Ok((String::new(), Vec::new())),
            },
            Err(err) => Err(err),
        };

        match final_result {
            Ok((resolved_title, chapters)) if !chapters.is_empty() => {
                let id_progreso = story_id.clone();
                let saved_index =
                    tokio::task::spawn_blocking(move || db::obtener_progreso(&id_progreso))
                        .await
                        .ok()
                        .flatten()
                        .unwrap_or(0);
                let chapter_id_index = selected_chapter_id.as_ref().and_then(|chapter_id| {
                    chapters
                        .iter()
                        .position(|chapter| chapter.id == *chapter_id)
                });
                let initial_index = selected_chapter
                    .or(chapter_id_index)
                    .unwrap_or(saved_index)
                    .min(chapters.len() - 1);

                if let Ok(mut state) = state_arc.lock() {
                    state.opened_story_id = story_id.clone();
                    state.opened_story_title = resolved_title;
                    state.opened_chapters = chapters;
                    state.current_chapter_index = initial_index;

                    if let Some(app) = app_weak.upgrade() {
                        actualizar_capitulo_en_ui(&app, &state);
                        app.set_is_loading(false);
                    }
                }
            }
            Ok(_) => {
                if let Some(app) = app_weak.upgrade() {
                    app.set_is_loading(false);
                    app.set_error_message(
                        "Esta historia aún no tiene capítulos disponibles.".into(),
                    );
                }
            }
            Err(err) => {
                eprintln!("Error cargando capítulos: {}", err);
                if let Some(app) = app_weak.upgrade() {
                    app.set_is_loading(false);
                    app.set_error_message(err.into());
                }
            }
        }

        if let Some(app) = app_weak.upgrade() {
            app.set_is_loading(false);
        }
    }))
    .unwrap();
}

fn cargar_detalles_en_ui(
    app_weak: slint::Weak<AppWindow>,
    state_arc: Arc<Mutex<AppState>>,
    wp: Arc<WattpadClient>,
    story_id: String,
) {
    if let Some(app) = app_weak.upgrade() {
        app.set_is_loading(true);
        app.set_error_message("".into());
    }
    slint::spawn_local(Compat::new(async move {
        let details_result = match api::obtener_detalles_historia(&wp, &story_id).await {
            Ok(details) => Ok(details),
            Err(network_error) => {
                let credentials = state_arc
                    .lock()
                    .ok()
                    .map(|state| (state.username.clone(), state.password.clone()));
                if let Some((username, password)) = credentials {
                    let local_id = story_id.clone();
                    match tokio::task::spawn_blocking(move || {
                        if !api::epub_descargado(&local_id) {
                            return Ok(None);
                        }
                        let epub = api::leer_epub_desencriptado(&local_id, &username, &password)?;
                        Ok::<_, String>(Some(epub))
                    })
                    .await
                    {
                        Ok(Ok(Some(epub))) => Ok(api::StoryDetails {
                            id: epub.story.id,
                            title: epub.story.title,
                            author: epub.story.author,
                            author_username: String::new(),
                            cover_url: epub.story.cover_url,
                            description: String::new(),
                            chapters: epub
                                .chapters
                                .into_iter()
                                .enumerate()
                                .map(|(index, chapter)| {
                                    let voting_available = chapter.id.parse::<u64>().is_ok();
                                    api::Chapter {
                                        id: chapter.id,
                                        title: chapter.title,
                                        index,
                                        votes: 0,
                                        voted: false,
                                        voting_available,
                                    }
                                })
                                .collect(),
                        }),
                        _ => Err(network_error),
                    }
                } else {
                    Err(network_error)
                }
            }
        };
        match details_result {
            Ok(details) => {
                let details_id = details.id.clone();
                let (metadata_saved, chapters_saved) = db::inicializar_db()
                    .and_then(|conn| {
                        let metadata = db::cargar_historias_descargadas(&conn)?
                            .iter()
                            .any(|story| story.id == details_id);
                        let chapters = db::historia_descargada(&conn, &details_id)?;
                        Ok((metadata, chapters))
                    })
                    .unwrap_or((false, false));
                let is_in_library =
                    metadata_saved || chapters_saved || api::epub_descargado(&details_id);
                let progress_chapter = db::obtener_progreso(&details_id)
                    .filter(|index| *index < details.chapters.len())
                    .map(|index| index.min(i32::MAX as usize) as i32)
                    .unwrap_or(-1);
                let cover = api::descargar_imagen_cache(
                    &details.cover_url,
                    &format!("details_cover_{}", details.id),
                )
                .await
                .and_then(|path| {
                    slint::Image::load_from_path(&path)
                        .map_err(|error| {
                            eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                            error
                        })
                        .ok()
                })
                .unwrap_or_default();
                let chapter_items = details
                    .chapters
                    .iter()
                    .map(|chapter| {
                        let _chapter_identity = (&chapter.id, chapter.index);
                        ChapterData {
                            id: chapter.id.clone().into(),
                            title: chapter.title.clone().into(),
                            votes: chapter.votes.min(i32::MAX as u64) as i32,
                            voted: chapter.voted,
                            voting_available: chapter.voting_available,
                        }
                    })
                    .collect::<Vec<_>>();
                if let Some(app) = app_weak.upgrade() {
                    app.set_current_story_is_in_library(is_in_library);
                    app.set_current_story_progress_chapter(progress_chapter);
                    app.set_current_story(StoryDetailsData {
                        id: details.id.into(),
                        title: details.title.into(),
                        author: details.author.into(),
                        author_username: details.author_username.into(),
                        cover,
                        description: details.description.into(),
                    });
                    app.set_detail_chapters(slint::ModelRc::new(slint::VecModel::from(
                        chapter_items,
                    )));
                    app.set_show_details(true);
                    app.set_is_loading(false);
                }
            }
            Err(err) => {
                if let Some(app) = app_weak.upgrade() {
                    app.set_error_message(err.into());
                    app.set_is_loading(false);
                }
            }
        }
    }))
    .unwrap();
}

fn limpiar_datos_ui_sesion(app: &AppWindow) {
    app.set_is_logged_in(false);
    app.set_is_reading(false);
    app.set_show_details(false);
    app.set_current_username("".into());
    app.set_profile_full_name("".into());
    app.set_profile_avatar(slint::Image::default());
    app.set_profile_followers(0);
    app.set_profile_following(0);
    app.set_profile_stories_count(0);
    app.set_profile_description("".into());
    app.set_home_stories(slint::ModelRc::default());
    app.set_library_stories(slint::ModelRc::default());
    app.set_search_results(slint::ModelRc::default());
    app.set_draft_status_message("".into());
    app.set_reader_story_title("".into());
    app.set_reader_chapter_title("".into());
    app.set_reader_chapter_index(0);
    app.set_reader_total_chapters(0);
    app.set_current_tab(0);
    app.set_error_message("".into());
}

fn main() -> Result<(), slint::PlatformError> {
    if let Err(e) = db::inicializar_db() {
        eprintln!("Advertencia al inicializar wattpad.db: {}", e);
    }

    let app = AppWindow::new()?;
    let tokio_rt =
        tokio::runtime::Runtime::new().expect("No se pudo inicializar el runtime de Tokio");
    let _tokio_guard = tokio_rt.enter();
    let app_state = Arc::new(Mutex::new(AppState::new()));
    let library_items = Arc::new(Mutex::new(Vec::<LibraryStoryItem>::new()));

    // Sincronizar estado inicial con la UI
    {
        let state = app_state.lock().unwrap();
        app.set_is_logged_in(state.is_logged_in);
        app.set_current_username(state.username.clone().into());
        app.set_current_tab(state.current_tab);
        app.set_is_offline(state.is_offline);
        app.set_is_reading(false);
        app.set_home_stories(slint::ModelRc::default());
        app.set_library_stories(slint::ModelRc::default());
    }

    // 1. Cargar sesión (wp_client, reqwest_client, cookie_store, tiene_token_en_disco)
    let (wp_client, http_client, cookie_store, tiene_sesion) = sesion::cargar_cliente();
    let wp_client = Arc::new(wp_client);
    let http_client = Arc::new(http_client);

    let app_handle = app.as_weak();
    let profile_history = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let profile_return_details = Arc::new(Mutex::new(false));
    let profile_story_return = Arc::new(Mutex::new(None::<String>));

    let app_profile = app_handle.clone();
    let wp_profile = Arc::clone(&wp_client);
    let history_profile = Arc::clone(&profile_history);
    let return_details_profile = Arc::clone(&profile_return_details);
    app.on_user_profile_requested(move |username| {
        let username = username.to_string();
        if username.trim().is_empty() {
            return;
        }
        if let Some(app) = app_profile.upgrade() {
            app.set_is_reading(false);
            if !app.get_show_user_profile() {
                if let Ok(mut history) = history_profile.lock() {
                    history.clear();
                    history.push(None);
                }
                if let Ok(mut back_to_details) = return_details_profile.lock() {
                    *back_to_details = app.get_show_details();
                }
            } else if let Ok(mut history) = history_profile.lock() {
                history.push(Some(app.get_viewed_profile_username().to_string()));
            }
        }
        iniciar_carga_perfil_publico(app_profile.clone(), Arc::clone(&wp_profile), username);
    });

    let app_profile_back = app_handle.clone();
    let wp_profile_back = Arc::clone(&wp_client);
    let history_back = Arc::clone(&profile_history);
    let return_details_back = Arc::clone(&profile_return_details);
    app.on_user_profile_back_requested(move || {
        let target = history_back.lock().ok().and_then(|mut h| h.pop()).flatten();
        if let Some(username) = target {
            iniciar_carga_perfil_publico(
                app_profile_back.clone(),
                Arc::clone(&wp_profile_back),
                username,
            );
        } else if let Some(app) = app_profile_back.upgrade() {
            app.set_show_user_profile(false);
            let restore_details = return_details_back.lock().map(|v| *v).unwrap_or(false);
            app.set_show_details(restore_details);
            if let Ok(mut flag) = return_details_back.lock() {
                *flag = false;
            }
        }
    });

    let app_profile_story = app_handle.clone();
    let state_profile_story = Arc::clone(&app_state);
    let wp_profile_story = Arc::clone(&wp_client);
    let story_return = Arc::clone(&profile_story_return);
    app.on_user_profile_story_requested(move |story_id| {
        let Some(app) = app_profile_story.upgrade() else {
            return;
        };
        if let Ok(mut return_to) = story_return.lock() {
            *return_to = Some(app.get_viewed_profile_username().to_string());
        }
        app.set_show_user_profile(false);
        cargar_detalles_en_ui(
            app_profile_story.clone(),
            Arc::clone(&state_profile_story),
            Arc::clone(&wp_profile_story),
            story_id.to_string(),
        );
    });

    // Si hay una cookie `token` guardada, verificamos con Wattpad si sigue vigente.
    if tiene_sesion {
        app.set_is_loading(true);
        let app_weak = app_handle.clone();
        let state_verify = Arc::clone(&app_state);
        let library_verify = Arc::clone(&library_items);
        let wp_verify = Arc::clone(&wp_client);
        let http_verify = Arc::clone(&http_client);
        let store_verify = Arc::clone(&cookie_store);

        slint::spawn_local(Compat::new(async move {
            match sesion::verificar_sesion(&http_verify).await {
                Ok(username) => {
                    println!("Sesión previa válida para @{}", username);
                    if let Ok(mut state) = state_verify.lock() {
                        state.is_logged_in = true;
                        state.username = username.clone();
                        state.session_salt = crypto::generar_salt();
                        state.is_offline = false;
                    }
                    if let Some(app) = app_weak.upgrade() {
                        app.set_current_username(username.into());
                        app.set_is_logged_in(true);
                        app.set_is_offline(false);
                        app.set_error_message("".into());
                        app.set_is_loading(false);
                    }
                    cargar_datos_usuario(app_weak, state_verify, wp_verify, library_verify);
                }
                Err(err) => {
                    eprintln!("La sesión guardada ya no es válida: {}", err);
                    sesion::cerrar_sesion(&http_verify, &store_verify).await;
                    if let Ok(mut state) = state_verify.lock() {
                        state.is_logged_in = false;
                        state.username.clear();
                        state.password.clear();
                        state.session_salt = [0u8; crypto::SALT_LEN];
                        state.user_profile = None;
                        state.library_stories.clear();
                    }
                    if let Some(app) = app_weak.upgrade() {
                        limpiar_datos_ui_sesion(&app);
                        app.set_is_loading(false);
                    }
                }
            }
        }))
        .unwrap();
    }

    let app_comments = app_handle.clone();
    app.on_reader_comments_requested(move |part_id| {
        let part_id = part_id.to_string();
        if part_id.trim().is_empty() {
            return;
        }
        let Some(app) = app_comments.upgrade() else {
            return;
        };
        app.set_reader_comments_loading(true);
        app.set_reader_comments_error("".into());
        app.set_reader_comments(slint::ModelRc::default());
        let app_weak = app_comments.clone();
        slint::spawn_local(Compat::new(async move {
            match api::obtener_comentarios_capitulo(&part_id).await {
                Ok(comments) => {
                    let mut items = Vec::with_capacity(comments.len());
                    for comment in comments {
                        let avatar = api::descargar_imagen_cache(
                            &comment.avatar_url,
                            &format!("comment_avatar_{}", comment.username),
                        )
                        .await
                        .and_then(|path| {
                            slint::Image::load_from_path(&path)
                                .map_err(|error| {
                                    eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                                    error
                                })
                                .ok()
                        })
                        .unwrap_or_default();
                        items.push(ReaderCommentItem {
                            username: comment.username.into(),
                            full_name: comment.full_name.into(),
                            avatar,
                            text: comment.text.into(),
                            date: comment.date.into(),
                            depth: comment.depth as i32,
                        });
                    }
                    if let Some(app) = app_weak.upgrade() {
                        if app.get_reader_chapter_id().as_str() == part_id {
                            app.set_reader_comments(slint::ModelRc::new(slint::VecModel::from(
                                items,
                            )));
                            app.set_reader_comments_error("".into());
                            app.set_reader_comments_loading(false);
                        }
                    }
                }
                Err(error) => {
                    if let Some(app) = app_weak.upgrade() {
                        if app.get_reader_chapter_id().as_str() == part_id {
                            app.set_reader_comments_error(error.into());
                            app.set_reader_comments_loading(false);
                        }
                    }
                }
            }
        }))
        .unwrap();
    });

    // --- Navegación (Bottom Navigation Bar) ---
    let app_handle_nav = app_handle.clone();
    let state_nav = Arc::clone(&app_state);

    app.on_tab_selected(move |tab_index| {
        if let Ok(mut state) = state_nav.lock() {
            state.current_tab = tab_index;
        }
        if let Some(app) = app_handle_nav.upgrade() {
            app.set_current_tab(tab_index);
            app.set_error_message("".into());
            app.set_draft_status_message("".into());
        }
    });

    app.on_open_notifications({
        let app_weak = app.as_weak();
        move || {
            if let Some(app) = app_weak.upgrade() {
                app.set_error_message("Notificaciones: próximamente.".into());
            }
        }
    });

    // --- Home: abrir historia destacada ---
    let app_handle_home = app_handle.clone();
    let state_home = Arc::clone(&app_state);
    let wp_home = Arc::clone(&wp_client);
    app.on_home_story_clicked(move |story_id| {
        cargar_detalles_en_ui(
            app_handle_home.clone(),
            Arc::clone(&state_home),
            Arc::clone(&wp_home),
            story_id.to_string(),
        );
    });

    // --- Crear: guardar borrador local ---
    let app_handle_draft = app_handle.clone();
    app.on_save_draft_requested(move |title, content| {
        let app_weak = app_handle_draft.clone();
        let titulo = title.to_string();
        let cuerpo = content.to_string();

        if titulo.trim().is_empty() && cuerpo.trim().is_empty() {
            if let Some(app) = app_weak.upgrade() {
                app.set_draft_status_message(
                    "Escribe un título o contenido antes de guardar.".into(),
                );
            }
            return;
        }

        if let Some(app) = app_weak.upgrade() {
            app.set_is_loading(true);
            app.set_draft_status_message("".into());
        }

        slint::spawn_local(Compat::new(async move {
            let texto_archivo = if titulo.trim().is_empty() {
                cuerpo
            } else {
                format!("Título: {}\n\n{}", titulo.trim(), cuerpo)
            };

            let res = tokio::task::spawn_blocking(move || {
                std::fs::write("borrador_historia.txt", texto_archivo)
                    .map_err(|e| format!("Error al guardar borrador: {}", e))
            })
            .await
            .map_err(|e| format!("Error interno al guardar borrador: {}", e))
            .and_then(|r| r);

            if let Some(app) = app_weak.upgrade() {
                app.set_is_loading(false);
                match res {
                    Ok(()) => app.set_draft_status_message(
                        "Borrador guardado en borrador_historia.txt".into(),
                    ),
                    Err(err) => app.set_draft_status_message(err.into()),
                }
            }
        }))
        .unwrap();
    });

    // --- Login ---
    let app_handle_login = app_handle.clone();
    let state_login = Arc::clone(&app_state);
    let library_login = Arc::clone(&library_items);
    let wp_login = Arc::clone(&wp_client);
    let http_login = Arc::clone(&http_client);
    let cookie_store_login = Arc::clone(&cookie_store);

    app.on_login_requested(move |username, password| {
        let app_weak = app_handle_login.clone();
        let state_arc = Arc::clone(&state_login);
        let library_arc = Arc::clone(&library_login);
        let wp = Arc::clone(&wp_login);
        let http = Arc::clone(&http_login);
        let cookie_store_arc = Arc::clone(&cookie_store_login);
        let user = username.to_string();
        let pass = password.to_string();

        if let Some(app) = app_weak.upgrade() {
            app.set_is_loading(true);
            app.set_error_message("".into());
        }

        slint::spawn_local(Compat::new(async move {
            match sesion::iniciar_sesion(&http, &cookie_store_arc, &user, &pass).await {
                Ok(info) => {
                    println!("Login exitoso como @{}", info.username);
                    if let Ok(mut state) = state_arc.lock() {
                        state.is_logged_in = true;
                        state.username = info.username.clone();
                        state.password = pass;
                        state.session_salt = crypto::generar_salt();
                        state.current_tab = 0;
                        state.is_offline = false;
                    }
                    if let Some(app) = app_weak.upgrade() {
                        app.set_current_username(info.username.into());
                        app.set_password("".into());
                        app.set_error_message("".into());
                        app.set_current_tab(0);
                        app.set_is_offline(false);
                        app.set_is_logged_in(true);
                        app.set_is_loading(false);
                    }
                    cargar_datos_usuario(app_weak, state_arc, wp, library_arc);
                }
                Err(msg) => {
                    eprintln!("Error de autenticación: {}", msg);
                    if let Some(app) = app_weak.upgrade() {
                        app.set_error_message(msg.into());
                        app.set_is_loading(false);
                    }
                }
            }
        }))
        .unwrap();
    });

    // --- Logout ---
    let app_handle_logout = app_handle.clone();
    let state_logout = Arc::clone(&app_state);
    let http_logout = Arc::clone(&http_client);
    let cookie_store_logout = Arc::clone(&cookie_store);

    app.on_logout_requested(move || {
        let app_weak = app_handle_logout.clone();
        let state_arc = Arc::clone(&state_logout);
        let http = Arc::clone(&http_logout);
        let store = Arc::clone(&cookie_store_logout);

        if let Some(app) = app_weak.upgrade() {
            app.set_is_loading(true);
        }

        slint::spawn_local(Compat::new(async move {
            sesion::cerrar_sesion(&http, &store).await;
            if let Ok(mut state) = state_arc.lock() {
                state.is_logged_in = false;
                state.username.clear();
                state.password.clear();
                state.session_salt = [0u8; crypto::SALT_LEN];
                state.current_tab = 0;
                state.user_profile = None;
                state.library_stories.clear();
                state.opened_story_id.clear();
                state.opened_story_title.clear();
                state.opened_chapters.clear();
                state.current_chapter_index = 0;
            }
            if let Some(app) = app_weak.upgrade() {
                limpiar_datos_ui_sesion(&app);
                app.set_is_loading(false);
            }
        }))
        .unwrap();
    });

    // --- Búsqueda ---
    let app_handle_search = app_handle.clone();
    let wp_search = Arc::clone(&wp_client);

    app.on_search_requested(move |query, filters| {
        let app_weak = app_handle_search.clone();
        let wp = Arc::clone(&wp_search);
        let q = query.to_string();
        let filtros = filters.to_string();

        if q.trim().is_empty() {
            return;
        }

        if let Some(app) = app_weak.upgrade() {
            app.set_is_loading(true);
            app.set_error_message("".into());
            app.set_search_results(slint::ModelRc::default());
        }

        slint::spawn_local(Compat::new(async move {
            match api::buscar_historias(&q, &filtros, &wp).await {
                Ok(stories) => {
                    let mut items = Vec::with_capacity(stories.len());
                    for story in stories {
                        let cover = api::descargar_imagen_cache(
                            &story.cover_url,
                            &format!("search_cover_{}", story.id),
                        )
                        .await
                        .and_then(|path| {
                            slint::Image::load_from_path(&path)
                                .map_err(|error| {
                                    eprintln!("[imagenes] Slint no pudo abrir la imagen: {error}");
                                    error
                                })
                                .ok()
                        })
                        .unwrap_or_default();
                        items.push(SearchStoryItem {
                            id: story.id.into(),
                            title: story.title.into(),
                            author: story.author.into(),
                            author_username: story.author_username.into(),
                            description: story.description.into(),
                            cover,
                            reads: story.reads.min(i32::MAX as u64) as i32,
                            votes: story.votes.min(i32::MAX as u64) as i32,
                            parts: story.parts.min(i32::MAX as u32) as i32,
                            is_completed: story.is_completed,
                            is_mature: story.is_mature,
                        });
                    }

                    if let Some(app) = app_weak.upgrade() {
                        app.set_search_results(slint::ModelRc::new(slint::VecModel::from(items)));
                        app.set_is_loading(false);
                    }
                }
                Err(msg) => {
                    eprintln!("Error en búsqueda: {}", msg);
                    if let Some(app) = app_weak.upgrade() {
                        app.set_error_message(msg.into());
                        app.set_is_loading(false);
                    }
                }
            }
        }))
        .unwrap();
    });

    let app_handle_search_story = app_handle.clone();
    let state_search_story = Arc::clone(&app_state);
    let wp_search_story = Arc::clone(&wp_client);
    app.on_search_story_clicked(move |story_id| {
        cargar_detalles_en_ui(
            app_handle_search_story.clone(),
            Arc::clone(&state_search_story),
            Arc::clone(&wp_search_story),
            story_id.to_string(),
        );
    });

    // --- Descarga de historia completa (EPUB cifrado) para lectura offline ---
    let app_handle_download = app_handle.clone();
    let state_download = Arc::clone(&app_state);
    let wp_download = Arc::clone(&wp_client);
    let library_download = Arc::clone(&library_items);

    app.on_download_story_requested(move |story_id| {
        let app_weak = app_handle_download.clone();
        let state_arc = Arc::clone(&state_download);
        let wp = Arc::clone(&wp_download);
        let stored_items = Arc::clone(&library_download);
        let id = story_id.to_string();

        if let Some(app) = app_weak.upgrade() {
            app.set_is_loading(true);
            app.set_error_message("".into());
        }

        slint::spawn_local(Compat::new(async move {
            let (username, password, salt) = {
                let Ok(mut state) = state_arc.lock() else {
                    if let Some(app) = app_weak.upgrade() {
                        app.set_error_message(
                            "No se pudo acceder al estado de la aplicación.".into(),
                        );
                        app.set_is_loading(false);
                    }
                    return;
                };
                if state.session_salt == [0u8; crypto::SALT_LEN] {
                    state.session_salt = crypto::generar_salt();
                }
                (
                    state.username.clone(),
                    state.password.clone(),
                    state.session_salt,
                )
            };

            match api::descargar_historia_completa(&wp, &id, &username, &password, &salt).await {
                Ok(num_capitulos) => {
                    println!(
                        "Historia {} descargada y encriptada ({} capítulos).",
                        id, num_capitulos
                    );
                    if let Ok(mut items) = stored_items.lock() {
                        for item in items.iter_mut() {
                            if item.id.as_str() == id {
                                item.is_downloaded = true;
                            }
                        }
                    }
                    if let Some(app) = app_weak.upgrade() {
                        let model = app.get_library_stories();
                        let updated: Vec<LibraryStoryItem> = model
                            .iter()
                            .map(|mut item| {
                                if item.id.as_str() == id {
                                    item.is_downloaded = true;
                                }
                                item
                            })
                            .collect();
                        app.set_library_stories(slint::ModelRc::new(slint::VecModel::from(
                            updated,
                        )));
                        app.set_is_loading(false);
                    }
                }
                Err(err) => {
                    eprintln!("Error descargando historia {}: {}", id, err);
                    if let Some(app) = app_weak.upgrade() {
                        app.set_error_message(err.into());
                        app.set_is_loading(false);
                    }
                }
            }

            if let Some(app) = app_weak.upgrade() {
                app.set_is_loading(false);
            }
        }))
        .unwrap();
    });

    let app_handle_add_library = app_handle.clone();
    let state_add_library = Arc::clone(&app_state);
    let wp_add_library = Arc::clone(&wp_client);
    let library_add_library = Arc::clone(&library_items);
    app.on_add_to_library_requested(move |story_id| {
        let id = story_id.to_string();
        let app_weak = app_handle_add_library.clone();
        if let Some(app) = app_weak.upgrade() {
            if app.get_current_story_is_in_library() {
                return;
            }
            app.set_is_loading(true);
            app.set_error_message("".into());
        }
        let wp = Arc::clone(&wp_add_library);
        let state = Arc::clone(&state_add_library);
        let stored_items = Arc::clone(&library_add_library);

        slint::spawn_local(Compat::new(async move {
            let result = async {
                let details = api::obtener_detalles_historia(&wp, &id).await?;
                let db_story = db::DbStory {
                    id: details.id.clone(),
                    title: details.title.clone(),
                    author: details.author.clone(),
                    cover_url: details.cover_url.clone(),
                };
                tokio::task::spawn_blocking(move || {
                    let mut conn = db::inicializar_db()?;
                    db::guardar_historia_metadata(&mut conn, &db_story)
                })
                .await
                .map_err(|err| format!("Error interno al guardar en biblioteca: {err}"))??;

                let library_story = api::LibraryStory {
                    id: details.id,
                    title: details.title,
                    author: details.author,
                    author_username: details.author_username,
                    cover_url: details.cover_url,
                };
                let item = construir_items_biblioteca(std::slice::from_ref(&library_story))
                    .await
                    .into_iter()
                    .next()
                    .ok_or_else(|| {
                        "No se pudo preparar la historia para la biblioteca.".to_string()
                    })?;
                Ok::<_, String>((library_story, item))
            }
            .await;

            match result {
                Ok((library_story, item)) => {
                    if let Ok(mut items) = stored_items.lock() {
                        if let Some(existing) =
                            items.iter_mut().find(|existing| existing.id == item.id)
                        {
                            *existing = item.clone();
                        } else {
                            items.push(item.clone());
                        }
                    }
                    if let Ok(mut state) = state.lock() {
                        if let Some(existing) = state
                            .library_stories
                            .iter_mut()
                            .find(|story| story.id == library_story.id)
                        {
                            *existing = library_story.clone();
                        } else {
                            state.library_stories.push(library_story);
                        }
                    }
                    if let Some(app) = app_weak.upgrade() {
                        let mut visible: Vec<LibraryStoryItem> =
                            app.get_library_stories().iter().collect();
                        if let Some(existing) =
                            visible.iter_mut().find(|existing| existing.id == item.id)
                        {
                            *existing = item;
                        } else {
                            visible.push(item);
                        }
                        app.set_library_stories(slint::ModelRc::new(slint::VecModel::from(
                            visible,
                        )));
                        if app.get_current_story().id.as_str() == id {
                            app.set_current_story_is_in_library(true);
                        }
                        app.set_is_loading(false);
                    }
                }
                Err(err) => {
                    eprintln!("No se pudo añadir la historia a la biblioteca: {err}");
                    if let Some(app) = app_weak.upgrade() {
                        app.set_error_message(err.into());
                        app.set_is_loading(false);
                    }
                }
            }
        }))
        .unwrap();
    });

    // --- Lectura offline desde EPUB cifrado (con respaldo SQLite/API) ---
    let app_handle_read = app_handle.clone();
    let state_read = Arc::clone(&app_state);
    let wp_read = Arc::clone(&wp_client);

    app.on_read_story_requested(move |story_id| {
        cargar_detalles_en_ui(
            app_handle_read.clone(),
            Arc::clone(&state_read),
            Arc::clone(&wp_read),
            story_id.to_string(),
        );
    });

    let app_continue = app_handle.clone();
    let state_continue = Arc::clone(&app_state);
    let wp_continue = Arc::clone(&wp_client);
    app.on_continue_reading_requested(move |story_id| {
        abrir_historia_para_lectura(
            app_continue.clone(),
            Arc::clone(&state_continue),
            Some(Arc::clone(&wp_continue)),
            story_id.to_string(),
            None,
            None,
        );
    });

    let app_library_options = app_handle.clone();
    let library_options = Arc::clone(&library_items);
    app.on_library_options_changed(move |query, sort_mode, filter_mode| {
        let items = library_options
            .lock()
            .map(|items| filtrar_ordenar_biblioteca(&items, query.as_str(), sort_mode, filter_mode))
            .unwrap_or_default();
        if let Some(app) = app_library_options.upgrade() {
            app.set_library_stories(slint::ModelRc::new(slint::VecModel::from(items)));
        }
    });

    let app_handle_chapter = app_handle.clone();
    let state_chapter = Arc::clone(&app_state);
    let wp_chapter = Arc::clone(&wp_client);
    app.on_chapter_clicked(move |chapter_index| {
        let Some(app) = app_handle_chapter.upgrade() else {
            return;
        };
        let story_id = app.get_current_story().id.to_string();
        abrir_historia_para_lectura(
            app_handle_chapter.clone(),
            Arc::clone(&state_chapter),
            Some(Arc::clone(&wp_chapter)),
            story_id,
            Some(chapter_index.max(0) as usize),
            None,
        );
    });

    let app_vote = app_handle.clone();
    app.on_chapter_vote_requested(move |chapter_index| {
        let Some(app) = app_vote.upgrade() else {
            return;
        };
        if !app.get_is_logged_in() {
            app.set_error_message("Inicia sesión para votar capítulos.".into());
            return;
        }
        let index = chapter_index.max(0) as usize;
        let Some(chapter) = app.get_detail_chapters().iter().nth(index) else {
            return;
        };
        if !chapter.voting_available {
            return;
        }
        let story_id = app.get_current_story().id.to_string();
        let part_id = chapter.id.to_string();
        let was_voted = chapter.voted;
        app.set_is_loading(true);
        let app_weak = app_vote.clone();
        slint::spawn_local(Compat::new(async move {
            match api::cambiar_voto_capitulo(&story_id, &part_id, was_voted).await {
                Ok(voted) => {
                    if let Some(app) = app_weak.upgrade() {
                        let mut chapters = app.get_detail_chapters().iter().collect::<Vec<_>>();
                        if let Some(chapter) = chapters.get_mut(index) {
                            chapter.voted = voted;
                            chapter.votes = if voted {
                                chapter.votes.saturating_add(1)
                            } else {
                                chapter.votes.saturating_sub(1)
                            };
                        }
                        app.set_detail_chapters(slint::ModelRc::new(slint::VecModel::from(
                            chapters,
                        )));
                        app.set_error_message("".into());
                        app.set_is_loading(false);
                    }
                }
                Err(error) => {
                    if let Some(app) = app_weak.upgrade() {
                        app.set_error_message(error.into());
                        app.set_is_loading(false);
                    }
                }
            }
        }))
        .unwrap();
    });

    let app_handle_details_back = app_handle.clone();
    let wp_details_back = Arc::clone(&wp_client);
    let profile_story_back = Arc::clone(&profile_story_return);
    app.on_details_back_clicked(move || {
        if let Some(app) = app_handle_details_back.upgrade() {
            app.set_show_details(false);
            app.set_error_message("".into());
            let return_to_profile = profile_story_back.lock().ok().and_then(|mut p| p.take());
            if let Some(username) = return_to_profile {
                iniciar_carga_perfil_publico(
                    app_handle_details_back.clone(),
                    Arc::clone(&wp_details_back),
                    username,
                );
            }
        }
    });

    // --- Controles del lector ---
    let app_handle_close = app_handle.clone();
    app.on_close_reader_requested(move || {
        if let Some(app) = app_handle_close.upgrade() {
            app.set_is_reading(false);
        }
    });

    let app_handle_prev = app_handle.clone();
    let state_prev = Arc::clone(&app_state);
    app.on_prev_chapter_requested(move || {
        if let Ok(mut state) = state_prev.lock() {
            if state.current_chapter_index > 0 {
                state.current_chapter_index -= 1;
                if !state.opened_story_id.trim().is_empty() {
                    if let Err(err) =
                        db::guardar_progreso(&state.opened_story_id, state.current_chapter_index)
                    {
                        eprintln!("No se pudo guardar el progreso de lectura: {err}");
                    }
                }
                if let Some(app) = app_handle_prev.upgrade() {
                    actualizar_capitulo_en_ui(&app, &state);
                }
            }
        }
    });

    let app_handle_next = app_handle.clone();
    let state_next = Arc::clone(&app_state);
    app.on_next_chapter_requested(move || {
        if let Ok(mut state) = state_next.lock() {
            if state.current_chapter_index + 1 < state.opened_chapters.len() {
                state.current_chapter_index += 1;
                if !state.opened_story_id.trim().is_empty() {
                    if let Err(err) =
                        db::guardar_progreso(&state.opened_story_id, state.current_chapter_index)
                    {
                        eprintln!("No se pudo guardar el progreso de lectura: {err}");
                    }
                }
                if let Some(app) = app_handle_next.upgrade() {
                    actualizar_capitulo_en_ui(&app, &state);
                }
            }
        }
    });

    let app_handle_prefs = app_handle.clone();
    let state_prefs = Arc::clone(&app_state);
    app.on_reader_prefs_changed(move |font_size, font_family, theme| {
        let prefs = lector_web::ReaderPrefs {
            font_size: font_size.clamp(12, 36) as u32,
            font_family: font_family.to_string(),
            theme: theme.to_string(),
        };
        lector_web::guardar_preferencias_lector(&prefs);
        let Some(app) = app_handle_prefs.upgrade() else {
            return;
        };
        app.set_reader_font_size(prefs.font_size as i32);
        app.set_reader_font_family(prefs.font_family.clone().into());
        app.set_reader_theme(prefs.theme.clone().into());
        if let Ok(state) = state_prefs.lock() {
            if let Some(chapter) = state.opened_chapters.get(state.current_chapter_index) {
                let html_capitulo =
                    lector_web::html_capitulo_con_titulo(&chapter.title, &chapter.content);
                match lector_web::renderizar_capitulo(&html_capitulo, &prefs) {
                    Ok(image) => app.set_reader_image(image),
                    Err(err) => {
                        eprintln!("No se pudo volver a renderizar el capítulo: {err}");
                        app.set_error_message("No se pudo actualizar la vista del lector.".into());
                    }
                }
            }
        }
    });

    // --- Notificaciones en segundo plano ---
    tokio::spawn(notifier::iniciar_notificaciones(Arc::clone(&wp_client)));

    app.run()
}
