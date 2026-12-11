// Main-origin commands, separate from the model tool dispatcher.
use super::*;
use crate::task_store::{
    skill_draft::{PublishedVersion, SkillDraft, VersionHistory},
    ChatBinding, PermissionDecision, TaskStore,
};

#[tauri::command]
pub fn chat_save_skill_draft(
    app: AppHandle,
    binding: ChatBinding,
    draft: SkillDraft,
) -> Result<(), String> {
    app.state::<TaskStore>()
        .save_skill_draft(&binding, &draft)
        .map_err(|_| "Не удалось сохранить черновик в этом чате.".into())
}

#[tauri::command]
pub fn chat_open_skill_candidate(app: AppHandle, binding: ChatBinding) -> Result<Value, String> {
    let candidate = app
        .state::<TaskStore>()
        .prepare_skill_candidate(&binding)
        .map_err(|_| "Нет доступного черновика с инструкцией.")?;
    let view = json!({"id":candidate.checkpoint,"draft":candidate.draft});
    *app.state::<Service>()
        .skill_review
        .lock()
        .map_err(|_| "Проверка недоступна.")? = Some((binding.bot_id, binding.chat_id, candidate));
    Ok(view)
}

#[tauri::command]
pub async fn chat_review_skill(
    app: AppHandle,
    binding: ChatBinding,
    checkpoint: String,
    publish: bool,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let service = app.state::<Service>();
        let candidate = {
            let mut pending = service
                .skill_review
                .lock()
                .map_err(|_| "Проверка недоступна.")?;
            if !pending.as_ref().is_some_and(|(bot, chat, c)| {
                bot == &binding.bot_id && chat == &binding.chat_id && c.checkpoint == checkpoint
            }) {
                return Err("Версия проверки устарела.".into());
            }
            pending.take().unwrap().2
        };
        let store = app.state::<TaskStore>();
        let approve = publish
            && app
                .dialog()
                .message(format!(
                    "Опубликовать просмотренную версию {checkpoint} в общем локальном каталоге?"
                ))
                .title(format!("Подтверждение владельца — {checkpoint}"))
                .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel)
                .blocking_show();
        let decision = if approve {
            PermissionDecision::Approved { checkpoint }
        } else {
            PermissionDecision::Denied {
                checkpoint,
                reason: "owner declined".into(),
            }
        };
        let inserted = store
            .decide_skill_candidate(&binding, candidate, decision)
            .map_err(|_| "Черновик изменился или недоступен. Откройте его снова.")?;
        Ok(if inserted {
            "Версия опубликована."
        } else if approve {
            "Эта версия уже есть в каталоге."
        } else {
            "Публикация отклонена."
        }
        .into())
    })
    .await
    .map_err(|_| "Не удалось открыть подтверждение.")?
}

#[tauri::command]
pub fn chat_latest_skill_versions(
    app: AppHandle,
    query: String,
) -> Result<Vec<PublishedVersion>, String> {
    app.state::<TaskStore>()
        .latest_text_versions(&query)
        .map_err(|_| "Не удалось прочитать каталог.".into())
}

#[tauri::command]
pub fn chat_open_skill_version(app: AppHandle, id: String) -> Result<SkillDraft, String> {
    app.state::<TaskStore>()
        .open_text_version(&id)
        .ok()
        .flatten()
        .ok_or_else(|| "Версия недоступна.".into())
}

#[tauri::command]
pub fn chat_skill_history(
    app: AppHandle,
    binding: ChatBinding,
    current: String,
) -> Result<Option<VersionHistory>, String> {
    app.state::<TaskStore>()
        .version_history(&binding, &current)
        .map_err(|_| "История недоступна.".into())
}

#[tauri::command]
pub async fn chat_restore_skill_version(
    app: AppHandle,
    binding: ChatBinding,
    current: String,
    target: String,
    revision: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store=app.state::<TaskStore>();
        let valid=store.version_history(&binding,&current).map_err(|_| "История недоступна.")?
            .is_some_and(|h| h.revision==revision && h.previous.contains(&target));
        if !valid {return Err("Выбор устарел или недоступен.".into());}
        let confirmed=app.dialog().message(format!("Текущая версия: {current}\nВыбранная версия: {target}\nИспользовать выбранную версию в снимках новых задач?"))
            .title(format!("Выбор версии — {current} → {target}"))
            .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel).blocking_show();
        if !confirmed {return Ok("Выбор отменён.".into());}
        if !store.restore_version(&binding,&current,&target,&revision).map_err(|_| "Не удалось выбрать версию.")? {
            return Err("Выбор устарел или недоступен.".into());
        }
        Ok(format!("Для новых задач выбрана версия {target}."))
    }).await.map_err(|_| "Не удалось открыть подтверждение.")?
}

#[tauri::command]
pub async fn chat_copy_skill_to_draft(
    app: AppHandle,
    binding: ChatBinding,
    id: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<TaskStore>();
        let draft = store
            .open_text_version(&id)
            .map_err(|_| "Версия недоступна.")?
            .ok_or("Версия недоступна.")?;
        if !app
            .dialog()
            .message(format!(
                "Заменить частный черновик бота {} просмотренной версией {id}?",
                binding.bot_id
            ))
            .title(format!("Сохранить в черновик — {id}"))
            .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel)
            .blocking_show()
        {
            return Ok("Копирование отменено.".into());
        }
        store
            .save_skill_draft(&binding, &draft)
            .map_err(|_| "Не удалось сохранить частный черновик.")?;
        Ok("Сохранено в частный черновик.".into())
    })
    .await
    .map_err(|_| "Не удалось открыть подтверждение.")?
}

#[tauri::command]
pub fn chat_task_skill_choices(
    app: AppHandle,
    binding: ChatBinding,
) -> Result<Vec<PublishedVersion>, String> {
    app.state::<TaskStore>()
        .task_skill_choices(&binding)
        .map_err(|_| "Не удалось прочитать версии навыков.".into())
}
