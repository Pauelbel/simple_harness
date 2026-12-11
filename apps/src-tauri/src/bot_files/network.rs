use crate::transport::{http_client, read_response};
use reqwest::Url;

pub(super) fn url(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|_| "Укажите полный HTTPS-адрес.")?;
    if raw.len() > 4096
        || url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Нужен HTTPS-адрес без логина, пароля и фрагмента.".into());
    }
    Ok(url)
}

pub(super) fn preview(raw: &str, method: &str, body: &str, reason: &str) -> Result<String, String> {
    let url = url(raw)?;
    if !matches!(method, "GET" | "POST")
        || (method == "GET" && !body.is_empty())
        || body.len() > 16_384
        || !crate::validation::label_ok(reason, 320)
    {
        return Err("Укажите причину и корректные параметры GET или POST.".into());
    }
    Ok(format!(
        "Зачем: {reason}\nЗапрос: {method} {url}\nТело запроса ({} байт):\n{body}",
        body.len()
    ))
}

pub(super) fn download(raw: &str, limit: usize) -> Result<Vec<u8>, String> {
    let url = url(raw)?;
    tauri::async_runtime::block_on(async {
        let response = http_client(false, 180)?
            .get(url)
            .send()
            .await
            .map_err(|_| "Не удалось скачать файл по HTTPS.")?;
        read_response(response, limit, "Загрузка").await
    })
}

pub(super) fn request(raw: &str, method: &str, body: &str, reason: &str) -> Result<String, String> {
    preview(raw, method, body, reason)?;
    let url = url(raw)?;
    tauri::async_runtime::block_on(async {
        let client = http_client(false, 35)?;
        let req = if method == "GET" {
            client.get(url)
        } else {
            client.post(url).body(body.to_owned())
        };
        let mut response = req
            .send()
            .await
            .map_err(|_| "Запрос по HTTPS завершился ошибкой.")?;
        if !response.status().is_success() {
            return Err(format!(
                "Сервер ответил HTTP {}. Переход на другой адрес требует отдельного разрешения.",
                response.status().as_u16()
            ));
        }
        let mut data = Vec::new();
        while data.len() < 12_288 {
            let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| "Не удалось прочитать ответ.")?
            else {
                break;
            };
            data.extend_from_slice(&chunk[..chunk.len().min(12_288 - data.len())]);
        }
        Ok(format!(
            "Внешние данные (начало ответа):\n{}",
            String::from_utf8_lossy(&data)
        ))
    })
}

pub(super) fn wheel_name(raw: &str, hash: &str) -> Result<String, String> {
    let url = url(raw)?;
    let name = url
        .path_segments()
        .and_then(|mut parts| parts.next_back())
        .unwrap_or("");
    if url.host_str() != Some("files.pythonhosted.org")
        || url.port().is_some()
        || url.query().is_some()
        || !name.ends_with("-py3-none-any.whl")
        || name.len() > 150
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        || hash.len() != 64
        || !hash.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err("Укажите прямой адрес колеса py3-none-any с PyPI и SHA-256.".into());
    }
    Ok(name.to_owned())
}
