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
        let mut command=std::process::Command::new(runtime.join("node.exe"));
        command.env_clear().current_dir(&runtime).arg(runtime.join("report.cjs")).arg(profile).arg(count.to_string()).creation_flags(0x08000000);
        for key in ["SystemRoot","WINDIR","ProgramFiles","ProgramFiles(x86)","TEMP","TMP","LOCALAPPDATA","USERPROFILE"]{
            if let Some(value)=std::env::var_os(key){command.env(key,value);}
        }
        let result=command.output().map_err(|_|"Не удалось запустить браузер отчёта.")?;
        if !result.status.success() || result.stdout!=count.to_string().as_bytes(){return Err("Не удалось прочитать локальную страницу в Microsoft Edge.".into())}
        Ok(Some(count))
    }).await.map_err(|_|"Чтение отчёта прервано.")?
}
