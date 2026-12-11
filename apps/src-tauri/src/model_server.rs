//! Extensions retain the loopback-only contract. Only the built-in chat may
//! explicitly opt in to a user-configured OpenAI-compatible endpoint.
use super::{keys, normalize_endpoint, Result};
use reqwest::{RequestBuilder, Url};
use serde::Deserialize;
use tauri::AppHandle;

const INVALID: &str =
    "Укажите базовый адрес HTTPS или локальный адрес HTTP без пароля и параметров.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Compatible {
    pub api_key: Option<String>,
    #[serde(default)]
    pub use_saved: bool,
}

pub(crate) struct Server {
    endpoint: String,
    key: Option<String>,
}

fn validate_key(key: &str) -> Result<()> {
    if key.is_empty() || key.len() > 2560 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Проверьте ключ API. В нём не должно быть пробелов и переносов строк.".into());
    }
    Ok(())
}

impl Server {
    pub fn local(server: &str) -> Result<Self> {
        Ok(Self {
            endpoint: normalize_endpoint(server)?,
            key: None,
        })
    }

    pub fn builtin(app: &AppHandle, server: &str, options: Option<Compatible>) -> Result<Self> {
        let Some(options) = options else {
            return Self::local(server);
        };
        let mut connection = Self::compatible(server, options.api_key)?;
        if options.use_saved && connection.key.is_none() {
            let key = keys::load(app, &connection.endpoint)?;
            validate_key(&key)?;
            connection.key = Some(key);
        }
        Ok(connection)
    }

    pub(super) fn compatible(server: &str, key: Option<String>) -> Result<Self> {
        let raw = server.trim();
        if raw.len() > 1024
            || raw.contains(['\\', '?', '#', '@', '%'])
            || raw.chars().any(|c| c.is_control() || c.is_whitespace())
            || raw.split('/').any(|s| matches!(s, "." | ".."))
        {
            return Err(INVALID.into());
        }
        let mut url = Url::parse(raw).map_err(|_| INVALID)?;
        let host = raw
            .split_once("://")
            .ok_or(INVALID)?
            .1
            .split('/')
            .next()
            .unwrap_or("");
        if url.port() == Some(0) || host.is_empty() || host.ends_with(':') || url.host().is_none() {
            return Err(INVALID.into());
        }
        match url.scheme() {
            "https" => {}
            "http" => {
                let name = host.split(':').next().unwrap_or("");
                if name.eq_ignore_ascii_case("localhost") {
                    url.set_host(Some("127.0.0.1")).map_err(|_| INVALID)?;
                } else if name != "127.0.0.1" && host != "[::1]" && !host.starts_with("[::1]:") {
                    return Err(INVALID.into());
                }
            }
            _ => return Err(INVALID.into()),
        }
        if url.path() == "/" {
            url.set_path("/v1");
        }
        if let Some(token) = &key {
            validate_key(token)?;
        }
        Ok(Self {
            endpoint: url.as_str().trim_end_matches('/').into(),
            key,
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
    // Both constructors accept plain HTTP only for validated loopback origins.
    pub fn is_local_http(&self) -> bool {
        self.endpoint.starts_with("http://")
    }
    pub(super) fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }
    pub fn authorize(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.key {
            Some(token) => req.bearer_auth(token),
            None => req,
        }
    }
}
