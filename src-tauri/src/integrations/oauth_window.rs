use crate::integrations::epic_api::EPIC_AUTH_URL;
use crate::integrations::gog_api::GOG_AUTH_URL;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use uuid::Uuid;

/// Opens an isolated, incognito native WebView popup for official Steam OpenID 2.0 login.
/// GameLauncher never sees the user's password or Steam Guard codes.
/// Returns the cryptographically verified SteamID64.
pub async fn run_steam_openid_popup(app: AppHandle) -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Yerel OpenID dinleyicisi başlatılamadı: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();

    let return_to = format!("http://127.0.0.1:{port}/steam/callback");
    let realm = format!("http://127.0.0.1:{port}/");

    let auth_url = format!(
        "https://steamcommunity.com/openid/login?openid.ns={}&openid.mode=checkid_setup&openid.return_to={}&openid.realm={}&openid.identity={}&openid.claimed_id={}",
        urlencoding::encode("http://specs.openid.net/auth/2.0"),
        urlencoding::encode(&return_to),
        urlencoding::encode(&realm),
        urlencoding::encode("http://specs.openid.net/auth/2.0/identifier_select"),
        urlencoding::encode("http://specs.openid.net/auth/2.0/identifier_select"),
    );

    let (close_tx, close_rx) = oneshot::channel::<()>();
    let close_tx = Arc::new(Mutex::new(Some(close_tx)));

    close_existing_popup(&app, "auth-steam");

    let parsed_url = auth_url
        .parse()
        .map_err(|e| format!("Steam OpenID URL hatası: {e}"))?;

    let popup = WebviewWindowBuilder::new(&app, "auth-steam", WebviewUrl::External(parsed_url))
        .title("Steam ile Güvenli Giriş (OpenID 2.0)")
        .inner_size(520.0, 720.0)
        .center()
        .incognito(true)
        .on_navigation(|url| matches!(url.scheme(), "https" | "http"))
        .build()
        .map_err(|e| format!("Giriş penceresi açılamadı: {e}"))?;

    let close_ref = Arc::clone(&close_tx);
    popup.on_window_event(move |ev| {
        if matches!(ev, WindowEvent::Destroyed) {
            if let Some(tx) = close_ref.lock().ok().and_then(|mut g| g.take()) {
                let _ = tx.send(());
            }
        }
    });

    // Wait for single loopback OpenID callback, window close, or 3-minute timeout
    let query_string = tokio::select! {
        res = wait_single_http_callback(listener) => res?,
        _ = close_rx => return Err("Steam giriş penceresi kullanıcı tarafından kapatıldı.".into()),
        _ = tokio::time::sleep(Duration::from_secs(180)) => {
            close_existing_popup(&app, "auth-steam");
            return Err("Steam giriş süresi doldu.".into());
        }
    };

    close_existing_popup(&app, "auth-steam");

    let params = parse_query_params(&query_string);
    let claimed_id = params
        .get("openid.claimed_id")
        .cloned()
        .ok_or_else(|| "Steam OpenID yanıtında kimlik bulunamadı.".to_string())?;

    // Cryptographically verify OpenID assertion directly with steamcommunity.com
    let mut verify_params: Vec<(String, String)> = params
        .into_iter()
        .map(|(k, v)| {
            if k == "openid.mode" {
                (k, "check_authentication".to_string())
            } else {
                (k, v)
            }
        })
        .collect();
    if !verify_params.iter().any(|(k, _)| k == "openid.mode") {
        verify_params.push(("openid.mode".into(), "check_authentication".into()));
    }

    let client = Client::builder()
        .user_agent("GameLauncher/0.1")
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let verify_resp = client
        .post("https://steamcommunity.com/openid/login")
        .form(&verify_params)
        .send()
        .await
        .map_err(|e| format!("Steam OpenID doğrulama hatası: {e}"))?;

    let verify_body = verify_resp
        .text()
        .await
        .map_err(|e| format!("Steam OpenID yanıtı okunamadı: {e}"))?;

    if !verify_body.contains("is_valid:true") {
        return Err("Steam OpenID imza doğrulaması başarısız oldu.".into());
    }

    let steam_id = claimed_id
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|id| id.chars().all(|c| c.is_ascii_digit()) && id.len() >= 15)
        .ok_or_else(|| "Geçersiz SteamID64 formatı.".to_string())?;

    Ok(steam_id.to_string())
}

/// Opens an isolated, incognito native WebView popup for official Epic Games OAuth2 login.
/// Captures the one-time authorization code automatically once Epic completes sign-in.
pub async fn run_epic_oauth_popup(app: AppHandle) -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Yerel OAuth dinleyicisi başlatılamadı: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    let nonce = Uuid::new_v4().to_string();

    let (close_tx, close_rx) = oneshot::channel::<()>();
    let close_tx = Arc::new(Mutex::new(Some(close_tx)));

    close_existing_popup(&app, "auth-epic");

    let parsed_url = EPIC_AUTH_URL
        .parse()
        .map_err(|e| format!("Epic OAuth URL hatası: {e}"))?;

    let nonce_for_load = nonce.clone();
    let popup = WebviewWindowBuilder::new(&app, "auth-epic", WebviewUrl::External(parsed_url))
        .title("Epic Games ile Güvenli Giriş (OAuth2)")
        .inner_size(540.0, 740.0)
        .center()
        .incognito(true)
        .on_navigation(|url| matches!(url.scheme(), "https" | "http"))
        .on_page_load(move |window, payload| {
            let url_str = payload.url().as_str();
            if url_str.starts_with("https://www.epicgames.com/id/api/redirect") {
                let js = format!(
                    r#"
                    (function() {{
                        try {{
                            var txt = document.body ? document.body.innerText : '';
                            var data = JSON.parse(txt);
                            if (data && data.authorizationCode) {{
                                window.location.replace('http://127.0.0.1:{port}/epic?nonce={nonce_for_load}&code=' + encodeURIComponent(data.authorizationCode));
                            }}
                        }} catch (e) {{}}
                    }})();
                    "#
                );
                let _ = window.eval(&js);
            }
        })
        .build()
        .map_err(|e| format!("Epic giriş penceresi açılamadı: {e}"))?;

    let close_ref = Arc::clone(&close_tx);
    popup.on_window_event(move |ev| {
        if matches!(ev, WindowEvent::Destroyed) {
            if let Some(tx) = close_ref.lock().ok().and_then(|mut g| g.take()) {
                let _ = tx.send(());
            }
        }
    });

    let query_string = tokio::select! {
        res = wait_single_http_callback(listener) => res?,
        _ = close_rx => return Err("Epic giriş penceresi kullanıcı tarafından kapatıldı.".into()),
        _ = tokio::time::sleep(Duration::from_secs(240)) => {
            close_existing_popup(&app, "auth-epic");
            return Err("Epic giriş süresi doldu.".into());
        }
    };

    close_existing_popup(&app, "auth-epic");

    let params = parse_query_params(&query_string);
    if params.get("nonce").map(|s| s.as_str()) != Some(nonce.as_str()) {
        return Err("OAuth güvenlik doğrulaması (nonce) uyuşmadı.".into());
    }
    params
        .get("code")
        .cloned()
        .filter(|c| !c.is_empty())
        .ok_or_else(|| "Epic yetkilendirme kodu alınamadı.".to_string())
}

/// Opens an isolated, incognito native WebView popup for official GOG OAuth2 login.
/// Intercepts the one-time authorization code directly in Rust memory on redirect.
pub async fn run_gog_oauth_popup(app: AppHandle) -> Result<String, String> {
    let (code_tx, code_rx) = oneshot::channel::<String>();
    let (close_tx, close_rx) = oneshot::channel::<()>();
    let code_tx = Arc::new(Mutex::new(Some(code_tx)));
    let close_tx = Arc::new(Mutex::new(Some(close_tx)));

    close_existing_popup(&app, "auth-gog");

    let parsed_url = GOG_AUTH_URL
        .parse()
        .map_err(|e| format!("GOG OAuth URL hatası: {e}"))?;

    let code_tx_nav = Arc::clone(&code_tx);
    let popup = WebviewWindowBuilder::new(&app, "auth-gog", WebviewUrl::External(parsed_url))
        .title("GOG ile Güvenli Giriş (OAuth2)")
        .inner_size(520.0, 720.0)
        .center()
        .incognito(true)
        .on_navigation(move |url| {
            let s = url.as_str();
            if s.starts_with("https://embed.gog.com/on_login_success") {
                if let Some(q) = url.query() {
                    let params = parse_query_params(q);
                    if let Some(code) = params.get("code").cloned() {
                        if let Some(tx) = code_tx_nav.lock().ok().and_then(|mut g| g.take()) {
                            let _ = tx.send(code);
                        }
                        return false;
                    }
                }
            }
            matches!(url.scheme(), "https" | "http")
        })
        .build()
        .map_err(|e| format!("GOG giriş penceresi açılamadı: {e}"))?;

    let close_ref = Arc::clone(&close_tx);
    popup.on_window_event(move |ev| {
        if matches!(ev, WindowEvent::Destroyed) {
            if let Some(tx) = close_ref.lock().ok().and_then(|mut g| g.take()) {
                let _ = tx.send(());
            }
        }
    });

    let code = tokio::select! {
        res = code_rx => res.map_err(|_| "GOG kodu alınamadı.".to_string())?,
        _ = close_rx => return Err("GOG giriş penceresi kullanıcı tarafından kapatıldı.".into()),
        _ = tokio::time::sleep(Duration::from_secs(240)) => {
            close_existing_popup(&app, "auth-gog");
            return Err("GOG giriş süresi doldu.".into());
        }
    };

    close_existing_popup(&app, "auth-gog");
    Ok(code)
}

fn close_existing_popup(app: &AppHandle, label: &str) {
    if let Some(win) = app.get_webview_window(label) {
        let _ = win.close();
    }
}

async fn wait_single_http_callback(listener: TcpListener) -> Result<String, String> {
    let (mut socket, _) = listener
        .accept()
        .await
        .map_err(|e| format!("Callback bağlantısı alınamadı: {e}"))?;

    let mut buf = vec![0u8; 16384];
    let n = socket
        .read(&mut buf)
        .await
        .map_err(|e| format!("Callback verisi okunamadı: {e}"))?;

    let req_str = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_str.lines().next().unwrap_or("");
    let target = first_line.split_whitespace().nth(1).unwrap_or("");
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("").to_string();

    let body = "<html><body style='background:#0e141b;color:#e5eef7;font-family:Segoe UI,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh'><h3>Giris basarili! Pencere kapatiliyor...</h3></body></html>";
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = socket.write_all(resp.as_bytes()).await;
    let _ = socket.shutdown().await;

    Ok(query)
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let dk = urlencoding::decode(k).map(|c| c.into_owned()).unwrap_or_else(|_| k.to_string());
            let dv = urlencoding::decode(v).map(|c| c.into_owned()).unwrap_or_else(|_| v.to_string());
            map.insert(dk, dv);
        }
    }
    map
}
