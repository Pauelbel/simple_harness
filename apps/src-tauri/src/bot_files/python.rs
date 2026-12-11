use super::{
    network,
    paths::{clean, Pinned},
};
use crate::validation::hex_digest;
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

const COMPONENTS: [(&str, &str, &str, usize); 3] = [
    ("host.zip","https://www.python.org/ftp/python/3.13.11/python-3.13.11-embed-amd64.zip","1ec066fb61ba5e8c73e29e048cd07c26850f74585e3a116005135b31b8004890",10_927_990),
    ("wasmtime.whl","https://files.pythonhosted.org/packages/8c/77/4ab35eab43a4c333c19b41c6150335444b95cb45069959e3ea73b3b6ad7b/wasmtime-51.0.0-py3-none-win_amd64.whl","ee0f1c5da515e1b8caaeb755102421a610704777830771d06290fb1e37a9cc49",8_013_557),
    ("wasi.whl","https://files.pythonhosted.org/packages/cc/9b/cf4dd5f322536a22386b7e8c03bf70fdb064b9e75abb8433b53b5291b253/wasi_python-0.1.7-py3-none-any.whl","56422778418171b1020d01e822ecba2393e9fcab704e90ecf6ae098469aa74fe",129_422_965),
];
const WHEEL_LIMIT: usize = 16 * 1024 * 1024;
#[cfg(test)]
#[path = "../../../../tests/native-python-project.rs"]
mod tests;
const WORKER: &str = include_str!("../../../../core/bots/script_worker.py");

pub(super) fn setup_preview() -> String {
    let urls = COMPONENTS
        .iter()
        .map(|(_, url, _, _)| format!("GET {url}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!("Установить изолированный Python для ботов (142 МиБ). Эти три запроса имеют пустое тело. Файлы проекта остаются на компьютере.\n{urls}")
}
fn home(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Профиль недоступен.")?
        .join("wasi-python-0.1.7-host31311"))
}
fn verify(data: &[u8], hash: &str) -> Result<(), String> {
    if !hex_digest(data).eq_ignore_ascii_case(hash) {
        return Err("SHA-256 скачанного файла не совпал.".into());
    }
    Ok(())
}
pub(super) fn setup(app: &AppHandle, stopped: &dyn Fn() -> bool) -> Result<String, String> {
    let destination = home(app)?;
    if destination.join("python.exe").is_file() {
        return Ok("Среда Python уже установлена.".into());
    }
    let parent = destination.parent().ok_or("Недоступен профиль.")?;
    fs::create_dir_all(parent).map_err(|_| "Не удалось создать каталог среды.")?;
    let stage = tempfile::tempdir_in(parent).map_err(|_| "Не удалось подготовить загрузку.")?;
    for (name, url, hash, limit) in COMPONENTS {
        if stopped() {
            return Err("Установка остановлена.".into());
        }
        let data = network::download(url, limit)?;
        verify(&data, hash)?;
        fs::write(stage.path().join(name), data).map_err(|_| "Не удалось сохранить загрузку.")?;
    }
    let runtime = app
        .path()
        .resource_dir()
        .map_err(|_| "Ядро недоступно.")?
        .join("agent-runtime");
    let status = Command::new(runtime.join("python.exe"))
        .current_dir(runtime)
        .args(["-I", "-S", "-B", "-m", "core.bots.install_runtime"])
        .arg(stage.path())
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "Не удалось запустить установку.")?;
    if !status.success() || stopped() {
        return Err("Установка среды не завершена.".into());
    }
    if fs::rename(stage.path().join("runtime"), &destination).is_err()
        && !destination.join("python.exe").is_file()
    {
        return Err("Не удалось сохранить готовую среду.".into());
    }
    Ok("Изолированный Python готов.".into())
}

pub(super) fn install(
    project: &Path,
    name: &str,
    data: &[u8],
    permitted: &dyn Fn(&Path) -> bool,
) -> Result<String, String> {
    let env = project.join(".venv");
    let path = env.join(name);
    if !permitted(&env) || !permitted(&path) {
        return Err("Запись библиотеки в .venv запрещена.".into());
    }
    let pin = Pinned::parent(env.clone())?;
    if !env.try_exists().map_err(|_| "Папка .venv недоступна.")? {
        fs::create_dir(&env).map_err(|_| "Не удалось создать .venv.")?
    }
    let _env = pin.directory()?;
    let target = Pinned::parent(path)?;
    if target.path.exists() {
        let mut existing = Vec::new();
        target
            .file(false)?
            .take((WHEEL_LIMIT + 1) as u64)
            .read_to_end(&mut existing)
            .map_err(|_| "Колесо недоступно.")?;
        if existing == data {
            return Ok("Эта версия уже установлена.".into());
        }
        return Err("Файл с таким именем уже существует.".into());
    }
    target.write_new(data)?;
    Ok(format!("Добавлена библиотека .venv/{name}."))
}
pub(super) fn download_wheel(url: &str, sha: &str) -> Result<Vec<u8>, String> {
    let data = network::download(url, WHEEL_LIMIT)?;
    verify(&data, sha)?;
    if !data.starts_with(b"PK\x03\x04") {
        return Err("Нужен файл wheel формата ZIP.".into());
    }
    Ok(data)
}

fn copy_packages(
    project: &Path,
    stage: &Path,
    permitted: &dyn Fn(&Path) -> bool,
) -> Result<(), String> {
    let env = project.join(".venv");
    if !permitted(&env) || !env.try_exists().map_err(|_| "Папка .venv недоступна.")?
    {
        return Ok(());
    }
    let pin = Pinned::parent(env.clone())?;
    let _env = pin.directory()?;
    let mut total = 0;
    for entry in fs::read_dir(env)
        .map_err(|_| "Папка .venv недоступна.")?
        .take(129)
    {
        let entry = entry.map_err(|_| "Не удалось прочитать .venv.")?;
        let name = entry.file_name();
        let path = entry.path();
        if !name.to_string_lossy().ends_with("-py3-none-any.whl") || !permitted(&path) {
            continue;
        }
        let checked = clean(&path.to_string_lossy())?;
        let mut input = Pinned::parent(checked)?
            .file(false)?
            .take((WHEEL_LIMIT + 1) as u64);
        let mut output =
            fs::File::create(stage.join(name)).map_err(|_| "Не удалось подготовить пакет.")?;
        let size =
            std::io::copy(&mut input, &mut output).map_err(|_| "Не удалось прочитать пакет.")?;
        total += size;
        if size > WHEEL_LIMIT as u64 || total > 64 * 1024 * 1024 {
            return Err("Превышен размер пакетов проекта.".into());
        }
    }
    Ok(())
}

pub(super) fn project_file(project: &Path, name: &str) -> Result<PathBuf, String> {
    let path = clean(&project.join(name).to_string_lossy())?;
    if path.parent() != Some(project) || path.file_name().and_then(|n| n.to_str()) != Some(name) {
        return Err("Укажите имя файла непосредственно в выбранной папке.".into());
    }
    Ok(path)
}

pub(super) fn run(
    app: &AppHandle,
    project: &Path,
    code: &str,
    input: &str,
    files: &[String],
    output: Option<&str>,
    permitted: &dyn Fn(&Path) -> bool,
    stopped: &dyn Fn() -> bool,
) -> Result<(String, Option<Vec<u8>>), String> {
    if code.is_empty() || code.len() > 16_384 || input.len() > 16_384 {
        return Err("Код и вход ограничены 16 КиБ каждый.".into());
    }
    let runtime = home(app)?;
    if !runtime.join("python.exe").is_file() {
        return Err(
            "Сначала вызови prepare_python для установки среды с согласия пользователя.".into(),
        );
    }
    let stage = tempfile::tempdir().map_err(|_| "Не удалось подготовить рабочую папку.")?;
    let packages = stage.path().join("packages");
    let inputs = stage.path().join("inputs");
    for folder in [&packages, &inputs] {
        fs::create_dir(folder).map_err(|_| "Не удалось создать временную папку.")?
    }
    copy_packages(project, &packages, permitted)?;
    if files.len() > 8 {
        return Err("Укажите до восьми входных файлов.".into());
    }
    let mut left = 16 * 1024 * 1024u64;
    for name in files {
        let path = project_file(project, name)?;
        if !permitted(&path) {
            return Err("Нет разрешения на чтение входного файла.".into());
        }
        let mut source = Pinned::parent(path)?.file(false)?.take(left + 1);
        let mut copy = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(inputs.join(name))
            .map_err(|_| "Проверьте имена входных файлов.")?;
        let size = std::io::copy(&mut source, &mut copy)
            .map_err(|_| "Не удалось скопировать входной файл.")?;
        left = left
            .checked_sub(size)
            .ok_or("Суммарный размер входных файлов превышает 16 МиБ.")?;
    }
    let mut child = Command::new(runtime.join("python.exe"))
        .current_dir(&runtime)
        .args(["-I", "-S", "-B", "-c", WORKER])
        .arg(stage.path())
        .arg(runtime.join("cache"))
        .env_remove("WASI_PYTHON_CACHE")
        .env_remove("WASI_PYTHON_ARTIFACTS")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Не удалось открыть Python.")?;
    let mut stdin = child.stdin.take().unwrap();
    let written = serde_json::to_writer(
        &mut stdin,
        &json!({"code":code,"input":input,"output":output}),
    );
    drop(stdin);
    let stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut data = Vec::new();
        stdout.take(96 * 1024).read_to_end(&mut data).map(|_| data)
    });
    let deadline = Instant::now() + Duration::from_secs(120);
    let done = loop {
        if written.is_err() || stopped() || Instant::now() >= deadline {
            break false;
        }
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => break false,
        }
    };
    if !done {
        let _ = child.kill();
    }
    let _ = child.wait();
    let data = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or("Не удалось прочитать результат Python.")?;
    if !done {
        return Err("Выполнение Python остановлено или среда недоступна.".into());
    }
    let result: Value =
        serde_json::from_slice(&data).map_err(|_| "Python вернул неверный результат.")?;
    if result["ok"] != true {
        return Err(format!(
            "Python: {} {}",
            result["limit"],
            result["stderr"].as_str().unwrap_or("")
        ));
    }
    let bytes = output
        .map(|_| {
            fs::read(stage.path().join("result"))
                .map_err(|_| "Скрипт не создал запрошенный выходной файл.")
        })
        .transpose()?;
    Ok((result.to_string(), bytes))
}
