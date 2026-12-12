use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Call {
    #[cfg(test)]
    DeleteText {
        path: String,
    },
    PreparePython {
        path: String,
    },
    RunPython {
        path: String,
        code: String,
        input: String,
        #[serde(default)]
        files: Vec<String>,
        #[serde(default)]
        output: Option<String>,
    },
    InstallPythonWheel {
        path: String,
        url: String,
        sha256: String,
    },
    HttpRequest {
        path: String,
        url: String,
        method: String,
        body: String,
        reason: String,
    },
    FindTextTools {
        path: String,
        query: String,
    },
    RunTextTool {
        path: String,
        input: String,
    },
    ListFiles {
        path: String,
    },
    ReadFile {
        path: String,
        offset: usize,
        count: usize,
    },
    SearchFiles {
        path: String,
        query: String,
    },
    WriteFile {
        path: String,
        content: String,
    },
    EditFile {
        path: String,
        old: String,
        replacement: String,
    },
    CreateDirectory {
        path: String,
    },
}
impl Call {
    pub(super) fn check_runtime_gate(&self) -> Result<(), String> {
        match self {
            Self::PreparePython { .. } | Self::RunPython { .. } | Self::InstallPythonWheel { .. } =>
                Err("Исполнение и установка Python закрыты до приёмки Windows 10.".into()),
            _ => Ok(()),
        }
    }

    pub fn path(&self) -> &str {
        match self {
            #[cfg(test)]
            Self::DeleteText { path } => path,
            Self::ListFiles { path }
            | Self::PreparePython { path }
            | Self::RunPython { path, .. }
            | Self::InstallPythonWheel { path, .. }
            | Self::HttpRequest { path, .. }
            | Self::FindTextTools { path, .. }
            | Self::RunTextTool { path, .. }
            | Self::ReadFile { path, .. }
            | Self::SearchFiles { path, .. }
            | Self::WriteFile { path, .. }
            | Self::EditFile { path, .. }
            | Self::CreateDirectory { path } => path,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            #[cfg(test)]
            Self::DeleteText { .. } => "delete_text",
            Self::PreparePython { .. } => "prepare_python",
            Self::RunPython { .. } => "run_python",
            Self::InstallPythonWheel { .. } => "install_python_wheel",
            Self::HttpRequest { .. } => "http_request",
            Self::FindTextTools { .. } => "find_text_tools",
            Self::RunTextTool { .. } => "run_text_tool",
            Self::ListFiles { .. } => "list_files",
            Self::ReadFile { .. } => "read_file",
            Self::SearchFiles { .. } => "search_files",
            Self::WriteFile { .. } => "write_file",
            Self::EditFile { .. } => "edit_file",
            Self::CreateDirectory { .. } => "create_directory",
        }
    }
    pub fn writes(&self) -> bool {
        #[cfg(test)]
        if matches!(self, Self::DeleteText { .. }) {
            return true;
        }
        matches!(
            self,
            Self::WriteFile { .. }
                | Self::EditFile { .. }
                | Self::CreateDirectory { .. }
                | Self::InstallPythonWheel { .. }
        )
    }
    pub fn needs_consent(&self) -> bool {
        matches!(
            self,
            Self::PreparePython { .. } | Self::InstallPythonWheel { .. } | Self::HttpRequest { .. }
        )
    }
    pub fn preview(&self) -> Result<String, String> {
        let bounded = |text: &str| text.len() <= 16 * 1024 && !text.contains('\0');
        match self {
            Self::PreparePython { .. } => Ok(super::python::setup_preview()),
            Self::InstallPythonWheel { url, sha256, .. } => {
                let name = super::network::wheel_name(url, sha256)?;
                Ok(format!("Добавить библиотеку в .venv/{name}\nGET {url}\nSHA-256: {sha256}\nТело запроса пустое."))
            }
            Self::HttpRequest {
                url,
                method,
                body,
                reason,
                ..
            } => super::network::preview(url, method, body, reason),
            Self::WriteFile { content, .. } if bounded(content) => Ok(content.clone()),
            Self::EditFile {
                old, replacement, ..
            } if !old.is_empty() && bounded(old) && bounded(replacement) => {
                Ok(format!("Было:\n{old}\n\nСтанет:\n{replacement}"))
            }
            Self::CreateDirectory { .. } => Ok("Создать папку, если она ещё не существует.".into()),
            _ => Err("Недопустимый размер или формат изменения.".into()),
        }
    }
}
