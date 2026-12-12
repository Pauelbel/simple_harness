use std::time::Duration;

type Result<T> = std::result::Result<T, String>;

pub(crate) fn http_builder(seconds: u64) -> reqwest::ClientBuilder {
    // Match the existing updater TLS provider; do not enable another provider.
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(seconds))
}

pub(crate) fn http_client(loopback: bool, seconds: u64) -> Result<reqwest::Client> {
    let mut client = http_builder(seconds);
    if loopback {
        client = client.no_proxy();
    }
    client
        .build()
        .map_err(|_| "Не удалось открыть HTTP-подключение.".into())
}

pub(crate) async fn read_response(
    mut response: reqwest::Response,
    limit: usize,
    source: &str,
) -> Result<Vec<u8>> {
    if !response.status().is_success() {
        return Err(format!("{source}: HTTP {}.", response.status().as_u16()));
    }
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(format!("{source}: ответ слишком большой."));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| format!("{source} не вернул полный ответ."))?
    {
        if bytes.len() + chunk.len() > limit {
            return Err(format!("{source}: ответ слишком большой."));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
