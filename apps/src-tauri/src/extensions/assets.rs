use super::{contract::supported, store::enabled_package};
use base64::{engine::general_purpose::STANDARD, Engine};
use tauri::{
    http::{Method, Request, Response},
    AppHandle,
};

pub(super) fn asset_route(path: &str) -> Option<(&str, &str)> {
    let (id, asset) = path.strip_prefix('/')?.split_once('/')?;
    (supported(id) && matches!(asset, "index.html" | "plugin.js" | "plugin.css"))
        .then_some((id, asset))
}

pub fn release_asset(app: &AppHandle, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let response = Response::builder()
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer");
    let lookup = asset_route(request.uri().path())
        .filter(|_| *request.method() == Method::GET && request.uri().query().is_none())
        .filter(|(_, name)| {
            *name != "index.html"
                || request
                    .headers()
                    .get("sec-fetch-dest")
                    .is_none_or(|v| v == "iframe")
        })
        .and_then(|(id, name)| enabled_package(app, id).ok().map(|pkg| (id, name, pkg)));
    let Some((id, name, pkg)) = lookup else {
        return response.status(404).body(Vec::new()).unwrap();
    };
    // Sandboxed documents have an opaque origin. Permit only this plugin's two fixed files.
    let sources = |name| {
        format!("http://msa-plugin.localhost/{id}/{name} https://msa-plugin.localhost/{id}/{name} msa-plugin://localhost/{id}/{name}")
    };
    let mut random = [0; 16];
    if ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut random).is_err() {
        return response.status(500).body(Vec::new()).unwrap();
    }
    let nonce = STANDARD.encode(random);
    #[cfg(windows)]
    let parent = crate::platform::main_origin();
    #[cfg(not(windows))]
    let parent = "https://tauri.localhost tauri://localhost";
    let csp = format!("default-src 'none'; script-src {}; style-src {} 'nonce-{nonce}'; img-src blob:; form-action 'none'; base-uri 'none'; frame-ancestors {parent}; sandbox allow-scripts allow-forms", sources("plugin.js"), sources("plugin.css"));
    let (kind, body) = match name {
        "plugin.js" => ("text/javascript; charset=utf-8", pkg.script),
        "plugin.css" => ("text/css; charset=utf-8", pkg.style),
        _ => (
            "text/html; charset=utf-8",
            format!(
                r#"<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="stylesheet" href="plugin.css"><script nonce="{nonce}" defer src="plugin.js"></script></head><body><div id="app"></div></body></html>"#
            ),
        ),
    };
    response
        .header("Content-Security-Policy", csp)
        .header("Content-Type", kind)
        .header("Access-Control-Allow-Origin", "null")
        .body(body.into_bytes())
        .unwrap()
}
