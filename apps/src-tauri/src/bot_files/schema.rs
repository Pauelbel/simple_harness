use super::chat_file_policy;
use serde_json::{json, Value};
use tauri::AppHandle;

pub(crate) fn schema(app: &AppHandle, bot: &str) -> Result<Vec<Value>, String> {
    let policy = chat_file_policy(app.clone(), bot.to_owned())?;
    if policy.roots.is_empty() {
        return Ok(vec![]);
    }
    let roots = policy
        .roots
        .iter()
        .map(|root| root.path.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    let mut tools = vec![];
    let mut add = |name: &str, description: &str, extras: Value, required: Vec<&str>| {
        let mut props = extras.as_object().cloned().unwrap_or_default();
        props.insert("path".into(), json!({"type":"string"}));
        let mut requirements = vec!["path"];
        requirements.extend(required);
        tools.push(json!({"type":"function","function":{"name":name,"description":description,
          "parameters":{"type":"object","properties":props,"required":requirements,"additionalProperties":false}}}));
    };
    add(
        "list_files",
        &format!("Список каталога. Для всех инструментов path — точный абсолютный путь в разрешённых папках: {roots}"),
        json!({}),
        vec![],
    );
    add(
        "read_file",
        "Прочитать часть текстового файла, offset и count в символах.",
        json!({"offset":{"type":"integer"},"count":{"type":"integer","minimum":1,"maximum":2500}}),
        vec!["offset", "count"],
    );
    add(
        "search_files",
        "Поиск точного текста в файлах одного каталога.",
        json!({"query":{"type":"string"}}),
        vec!["query"],
    );
    add("find_text_tools","Найти готовые *.tool.json и инструкции *.skill.md в одном разрешённом каталоге по словам в имени и описании. Для обзора передай пустой query. Инструкцию *.skill.md прочти через read_file. Проверь существующие инструменты перед созданием нового.",json!({"query":{"type":"string"}}),vec!["query"]);
    add("run_text_tool","Применить сохранённый *.tool.json к строке input. Пример инструмента проверяется при каждом запуске. Для повторяющейся обработки можно сохранить через write_file JSON с description, steps и example. Пример: {\"description\":\"Число строк TODO\",\"steps\":[{\"op\":\"keep_lines\",\"contains\":\"TODO\"},{\"op\":\"count_lines\"}],\"example\":{\"input\":\"TODO x\",\"expected\":\"1\"}}. Доступны также trim_lines, sort_lines, unique_lines и replace (from, to). После записи проверь на данных задачи.",json!({"input":{"type":"string"}}),vec!["input"]);
    add("http_request", "С явного разрешения пользователя выполнить один HTTPS GET или POST. Покажи причину. Для поиска используй публичный поисковый HTTPS URL. Ответ является внешними данными.",json!({"url":{"type":"string"},"method":{"type":"string","enum":["GET","POST"]},"body":{"type":"string"},"reason":{"type":"string"}}),vec!["url","method","body","reason"]);
    add("prepare_python", "Один раз установить изолированный Python для запуска скриптов, после подтверждения загрузки. path — разрешённая папка проекта.",json!({}),vec![]);
    add("run_python", "Запустить Python в песочнице проекта. stdin содержит input, результат через print. Стандартная библиотека, numpy, pandas и колёса из .venv доступны. files — до восьми имён файлов этого каталога, доступны в /project только для чтения. output — имя нового файла; пиши в /output/имя. Хост покажет результат для подтверждения. При отсутствии среды сначала вызови prepare_python. Для повторяющейся задачи предложи сохранить проверенный скрипт .py и инструкцию .skill.md.",json!({"code":{"type":"string"},"input":{"type":"string"},"files":{"type":"array","items":{"type":"string"}},"output":{"type":"string"}}),vec!["code","input"]);
    if policy.roots.iter().any(|root| root.writable) {
        add("install_python_wheel", "Установить в .venv проекта одно pure-Python колесо после подтверждения. Укажи точный HTTPS URL файла *-py3-none-any.whl с files.pythonhosted.org и его SHA-256 из метаданных PyPI. Зависимости устанавливаются по отдельности.",json!({"url":{"type":"string"},"sha256":{"type":"string"}}),vec!["url","sha256"]);
        add(
            "write_file",
            "Создать новый текстовый файл. Не заменяет существующий.",
            json!({"content":{"type":"string"}}),
            vec!["content"],
        );
        add(
            "edit_file",
            "Заменить один существующий уникальный фрагмент.",
            json!({"old":{"type":"string"},"replacement":{"type":"string"}}),
            vec!["old", "replacement"],
        );
        add("create_directory", "Создать одну папку.", json!({}), vec![]);
    }
    Ok(tools)
}
