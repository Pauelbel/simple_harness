use crate::task_store::{ChatBinding, TaskStore};
use std::os::windows::process::CommandExt;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn chat_read_queue_report(
    app: AppHandle,
    binding: ChatBinding,
) -> Result<Option<u32>, String> {
    tauri::async_runtime::spawn_blocking(move ||{
        let store=app.state::<TaskStore>();
        let directory=store.memory_path(&binding).map_err(|_|"Неизвестный бот.")?;
        let owner=uuid::Uuid::parse_str(&binding.bot_id).map_err(|_|"Некорректный бот.")?;
        if !app.dialog().message("Разрешить браузеру прочитать локальную страницу «Отчёт очереди»? Страница содержит только количество задач этого бота.").title("Доступ к отчёту очереди").buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancel).blocking_show(){return Ok(None)}
        let db=store.open().map_err(|_|"Журнал недоступен.")?;
        let count:u32=db.query_row("SELECT count(*) FROM tasks WHERE bot_id=?",[&binding.bot_id],|r|r.get(0)).map_err(|_|"Журнал недоступен.")?;
        let runtime=app.path().resource_dir().map_err(|_|"Компонент браузера недоступен.")?.join("browser-report");
        let profile=directory.with_file_name(format!("browser-report-{owner}"));
        let mut command=offline_helper(&runtime,&profile);
        command.arg(count.to_string());
        let result=command.output().map_err(|_|"Не удалось запустить браузер отчёта.")?;
        match result.status.code() {
            Some(0) if result.stdout == count.to_string().as_bytes() => {}
            Some(0 | 12) => return Err("Содержимое отчёта не прошло проверку.".into()),
            Some(11) => return Err("Edge открылся, но не удалось прочитать документ отчёта.".into()),
            Some(15) => return Err("Microsoft Edge не найден.".into()),
            Some(16) => return Err("Microsoft Edge завершился при запуске.".into()),
            Some(17) => return Err("Истекло время ожидания запуска Edge.".into()),
            Some(14) => return Err("Не удалось загрузить установленный компонент Playwright.".into()),
            Some(13) => return Err("Не удалось закрыть браузер отчёта.".into()),
            Some(10) => return Err("Playwright не смог открыть защищённый профиль Edge.".into()),
            Some(code) => return Err(format!("Помощник завершился до получения отчёта (код {code}).")),
            None => return Err("Процесс помощника был прерван.".into()),
        }
        Ok(Some(count))
    }).await.map_err(|_|"Чтение отчёта прервано.")?
}

fn offline_helper(runtime:&std::path::Path,profile:&std::path::Path)->std::process::Command {
    let mut command=std::process::Command::new(runtime.join("node.exe"));
        command.env_clear().current_dir(&runtime).arg("report.cjs").arg(profile).creation_flags(0x08000000);
        for key in ["SystemRoot","WINDIR","ProgramFiles","ProgramFiles(x86)","TEMP","TMP","LOCALAPPDATA","APPDATA","PROGRAMDATA","USERPROFILE"]{
            if let Some(value)=std::env::var_os(key){command.env(key,value);}
        }
        if let Some(root)=std::env::var_os("SystemRoot") {
            command.env("PATH",std::path::Path::new(&root).join("System32"));
        }
    command
}

// No command registration or packaged entry point until native acceptance.
#[cfg(test)]
#[path = "browser_text_fixture.rs"]
mod browser_text_fixture;

#[path = "browser_page.rs"]
pub(crate) mod browser_page;
