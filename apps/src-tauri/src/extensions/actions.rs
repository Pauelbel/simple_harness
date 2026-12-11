use super::contract::Package;
use super::store::enabled_package;
use crate::models::server::{Compatible, Server};
use crate::models::{request_with_messages, ChatMessage, ChatStream, ModelAction, ModelReply};
use crate::validation::b64;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::rand::{SecureRandom, SystemRandom};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const MAX_IMAGE: usize = 8 * 1024 * 1024;
const MAX_PREVIEW: usize = 128 * 1024;
const INVALID: &str = "Выберите изображение PNG, JPEG или WebP до 8 МБ.";
const MISSING: &str = "Изображение недоступно. Прикрепите его заново.";
const STORAGE: &str = "Не удалось сохранить изображение. Проверьте место на диске.";

fn uses(pkg: &Package, service: &str) -> bool {
    pkg.sidebar
        .as_ref()
        .is_some_and(|ui| ui.uses.iter().any(|s| s == service))
}

fn require_images(pkg: &Package) -> Result<(), String> {
    if uses(pkg, "images") {
        Ok(())
    } else {
        Err("Плагин не запросил доступ к изображениям.".into())
    }
}

fn image_directory(app: &AppHandle, owner: &str) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|root| root.join("plugins").join("workspaces").join(owner))
        .map_err(|_| STORAGE.into())
}

fn mime(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Ok("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok("image/webp")
    } else {
        Err(INVALID.into())
    }
}

fn store(root: &Path, bytes: &str, preview: &str) -> Result<String, String> {
    let original = b64(bytes, MAX_IMAGE).ok_or(INVALID)?;
    let thumbnail = b64(preview, MAX_PREVIEW).ok_or(INVALID)?;
    mime(&original)?;
    mime(&thumbnail)?;
    fs::create_dir_all(root).map_err(|_| STORAGE)?;
    let mut random = [0u8; 16];
    SystemRandom::new().fill(&mut random).map_err(|_| STORAGE)?;
    let id = format!("{:032x}", u128::from_be_bytes(random));
    for (ext, data) in [("bin", original), ("thumb", thumbnail)] {
        let mut temp = tempfile::NamedTempFile::new_in(root).map_err(|_| STORAGE)?;
        temp.write_all(&data).map_err(|_| STORAGE)?;
        temp.persist_noclobber(root.join(format!("{id}.{ext}")))
            .map_err(|_| STORAGE)?;
    }
    Ok(id)
}

fn read_image(root: &Path, id: &str, preview: bool) -> Result<Vec<u8>, String> {
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(MISSING.into());
    }
    let (extension, limit) = if preview {
        ("thumb", MAX_PREVIEW)
    } else {
        ("bin", MAX_IMAGE)
    };
    let path = root.join(format!("{id}.{extension}"));
    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= limit as u64) {
        return Err(MISSING.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| MISSING)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| MISSING)?;
    if bytes.len() > limit {
        return Err(INVALID.into());
    }
    mime(&bytes)?;
    Ok(bytes)
}

#[tauri::command]
pub async fn release_image_store(
    app: AppHandle,
    owner: String,
    bytes: String,
    preview: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        require_images(&enabled_package(&app, &owner)?)?;
        store(&image_directory(&app, &owner)?, &bytes, &preview)
    })
    .await
    .map_err(|_| STORAGE)?
}

#[tauri::command]
pub async fn release_image_preview(
    app: AppHandle,
    owner: String,
    id: String,
) -> Result<String, String> {
    require_images(&enabled_package(&app, &owner)?)?;
    Ok(STANDARD.encode(read_image(&image_directory(&app, &owner)?, &id, true)?))
}

#[tauri::command]
pub async fn release_model_request(
    app: AppHandle,
    provider: Option<String>,
    consumer: Option<String>,
    action: ModelAction,
    server: String,
    model: Option<String>,
    messages: Option<Vec<ChatMessage>>,
    images: Option<Vec<String>>,
) -> Result<ModelReply, String> {
    let provider = provider
        .as_deref()
        .ok_or("Подключите поставщика моделей в настройках.")?;
    let source = enabled_package(&app, provider)?;
    if !source
        .sidebar
        .is_some_and(|ui| ui.provides.iter().any(|s| s == "completion"))
    {
        return Err("Подключите поставщика моделей в настройках.".into());
    }
    let ids = images.unwrap_or_default();
    if matches!(action, ModelAction::Reply) {
        let owner = consumer.as_deref().ok_or("Не выбран получатель ответа.")?;
        let target = enabled_package(&app, owner)?;
        if !uses(&target, "completion") {
            return Err("Доступ к модели не запрошен этим плагином.".into());
        }
        if !ids.is_empty() {
            require_images(&target)?;
        }
    }
    let result = run_model(
        app,
        consumer.as_deref(),
        action,
        Server::local(&server)?,
        model,
        messages,
        ids,
        None,
    )
    .await?;
    // Published extension API v2 returns plain text.
    Ok(match result {
        ModelReply::Answer { content, .. } => ModelReply::Probe(content),
        other => other,
    })
}

const BUILTIN_CHAT: &str = "_chat";

#[tauri::command]
pub async fn chat_image_store(
    app: AppHandle,
    bytes: String,
    preview: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        store(&image_directory(&app, BUILTIN_CHAT)?, &bytes, &preview)
    })
    .await
    .map_err(|_| STORAGE)?
}

#[tauri::command]
pub fn chat_image_preview(app: AppHandle, id: String) -> Result<String, String> {
    Ok(STANDARD.encode(read_image(
        &image_directory(&app, BUILTIN_CHAT)?,
        &id,
        true,
    )?))
}

#[tauri::command]
pub async fn chat_request(
    app: AppHandle,
    compatible: Option<Compatible>,
    action: ModelAction,
    server: String,
    model: Option<String>,
    messages: Option<Vec<ChatMessage>>,
    images: Option<Vec<String>>,
) -> Result<ModelReply, String> {
    let server = Server::builtin(&app, &server, compatible)?;
    run_model(
        app,
        Some(BUILTIN_CHAT),
        action,
        server,
        model,
        messages,
        images.unwrap_or_default(),
        None,
    )
    .await
}

#[tauri::command]
pub async fn chat_stream(
    app: AppHandle,
    compatible: Option<Compatible>,
    server: String,
    model: String,
    messages: Vec<ChatMessage>,
    images: Vec<String>,
    progress: crate::models::Progress,
    run_id: Option<String>,
    max_tokens: Option<usize>,
    bot_id: Option<String>,
    review_goal: Option<bool>,
    max_input: Option<usize>,
    temperature: Option<f64>,
) -> Result<ModelReply, String> {
    #[cfg(windows)]
    if let Some(id) = &bot_id {
        if app
            .state::<crate::task_store::TaskStore>()
            .registered_bot(id)
            .map_err(|_| "Не удалось проверить регистрацию бота.")?
        {
            return Err("Для зарегистрированного бота требуется запуск через очередь.".into());
        }
    }
    if max_tokens.is_some_and(|n| !(64..=4096).contains(&n)) {
        return Err("Некорректный лимит генерации.".into());
    }
    if temperature.is_some_and(|value| ![0.2, 0.7, 1.0].contains(&value)) {
        return Err("Выберите уровень температуры.".into());
    }
    let server = Server::builtin(&app, &server, compatible)?;
    run_model(
        app,
        Some(BUILTIN_CHAT),
        ModelAction::Reply,
        server,
        Some(model),
        Some(messages),
        images,
        Some(ChatStream {
            progress,
            run_id,
            max_tokens,
            bot_id,
            review_goal: review_goal.unwrap_or(false),
            max_input,
            temperature,
        }),
    )
    .await
}

#[tauri::command]
pub fn chat_cancel(app: AppHandle, run_id: String) {
    #[cfg(windows)]
    app.state::<crate::agent::Tasks>().cancel(&run_id);
    #[cfg(not(windows))]
    let _ = (app, run_id);
}

async fn run_model(
    app: AppHandle,
    consumer: Option<&str>,
    action: ModelAction,
    server: Server,
    model: Option<String>,
    messages: Option<Vec<ChatMessage>>,
    ids: Vec<String>,
    stream: Option<ChatStream>,
) -> Result<ModelReply, String> {
    if ids.len() > 4 || (!ids.is_empty() && !matches!(action, ModelAction::Reply)) {
        return Err("К сообщению можно прикрепить до четырёх изображений.".into());
    }
    let mut urls = Vec::new();
    for id in ids {
        let raw = read_image(
            &image_directory(&app, consumer.ok_or(INVALID)?)?,
            &id,
            false,
        )?;
        urls.push(format!(
            "data:{};base64,{}",
            mime(&raw)?,
            STANDARD.encode(raw)
        ));
    }
    #[cfg(windows)]
    if matches!(action, ModelAction::Reply) {
        return tauri::async_runtime::spawn_blocking(move || {
            crate::agent::reply(
                app,
                server,
                model,
                messages.unwrap_or_default(),
                urls,
                stream,
            )
        })
        .await
        .map_err(|_| "Ошибка выполнения задачи агента.")?;
    }
    request_with_messages(
        action,
        &server,
        model.as_deref(),
        messages.as_deref(),
        &urls,
        stream.as_ref(),
    )
    .await
}

#[cfg(test)]
#[path = "../../../../tests/native-release-actions.rs"]
mod tests;
