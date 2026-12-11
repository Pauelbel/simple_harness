use serde_json::Value;
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
};
use tauri::{AppHandle, Manager};

#[tauri::command]
pub async fn chat_plan_compaction(app: AppHandle, batch: Value) -> Result<usize, String> {
    let runtime = app
        .path()
        .resource_dir()
        .map_err(|_| "Ядро недоступно.")?
        .join("agent-runtime");
    let source = serde_json::to_vec(&batch).map_err(|_| "Неверный контекст.")?;
    if source.len() > 4 * 1024 * 1024 {
        return Err("Слишком много реплик для одного запроса.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let mut child = Command::new(runtime.join("python.exe"))
            .current_dir(runtime)
            .args(["-I", "-S", "-B", "-m", "core.bots.compaction"])
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Не удалось запустить планирование контекста.")?;
        let written = child.stdin.take().unwrap().write_all(&source);
        let result = child
            .wait_with_output()
            .map_err(|_| "Ошибка планирования контекста.")?;
        if written.is_err() || !result.status.success() {
            return Err("Некорректный план сжатия.".into());
        }
        serde_json::from_slice(&result.stdout)
            .map_err(|_| "Не удалось прочитать план сжатия.".into())
    })
    .await
    .map_err(|_| "Ошибка ядра.")?
}
