use crate::integrations::battlenet_api::BattleNetWebSyncPayload;
use crate::integrations::ea_api::{EA_LOGIN_URL, EA_TOKEN_URL};
use crate::integrations::epic_api::EPIC_AUTH_URL;
use crate::integrations::gog_api::GOG_AUTH_URL;
use crate::integrations::xbox_api::{
    poll_xbox_device_code, start_xbox_device_code, XboxOAuthTokens,
};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::webview::PageLoadEvent;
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
            if payload.event() != PageLoadEvent::Finished {
                return;
            }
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

/// Opens an isolated, incognito native WebView popup for official Microsoft / Xbox login using
/// xbox.com's OAuth 2.0 Device Code flow (required by Microsoft Store Collections API to return
/// ONLY permanently owned games instead of played title history).
/// The verification URL pre-fills the one-time code (`?otc=`) automatically; Rust polls for token
/// approval in the background and closes the popup the instant sign-in completes.
pub async fn run_xbox_oauth_popup(app: AppHandle) -> Result<XboxOAuthTokens, String> {
    let client = Client::builder()
        .user_agent("GameLauncher/0.2")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let dc = start_xbox_device_code(&client).await?;
    let auth_link = dc.link_with_code();

    let (close_tx, close_rx) = oneshot::channel::<()>();
    let close_tx = Arc::new(Mutex::new(Some(close_tx)));

    close_existing_popup(&app, "auth-xbox");

    let parsed_url = auth_link
        .parse()
        .map_err(|e| format!("Xbox OAuth URL hatası: {e}"))?;

    let title = format!("Xbox / Microsoft ile Güvenli Giriş — Kod: {}", dc.user_code);
    let popup = WebviewWindowBuilder::new(&app, "auth-xbox", WebviewUrl::External(parsed_url))
        .title(&title)
        .inner_size(520.0, 740.0)
        .center()
        .incognito(true)
        .on_navigation(|url| matches!(url.scheme(), "https" | "http"))
        .build()
        .map_err(|e| format!("Xbox giriş penceresi açılamadı: {e}"))?;

    let close_ref = Arc::clone(&close_tx);
    popup.on_window_event(move |ev| {
        if matches!(ev, WindowEvent::Destroyed) {
            if let Some(tx) = close_ref.lock().ok().and_then(|mut g| g.take()) {
                let _ = tx.send(());
            }
        }
    });

    let tokens = tokio::select! {
        res = poll_xbox_device_code(&client, &dc) => res?,
        _ = close_rx => return Err("Xbox giriş penceresi kullanıcı tarafından kapatıldı.".into()),
        _ = tokio::time::sleep(Duration::from_secs(300)) => {
            close_existing_popup(&app, "auth-xbox");
            return Err("Xbox giriş süresi doldu.".into());
        }
    };

    close_existing_popup(&app, "auth-xbox");
    Ok(tokens)
}

/// Opens an isolated, incognito native WebView popup for official EA Account login.
/// Once EA completes sign-in, automatically retrieves the OAuth access token from `accounts.ea.com`
/// and passes it to our local loopback listener without ever touching the user's password.
pub async fn run_ea_oauth_popup(app: AppHandle) -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Yerel EA OAuth dinleyicisi başlatılamadı: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    let nonce = Uuid::new_v4().to_string();

    let (close_tx, close_rx) = oneshot::channel::<()>();
    let close_tx = Arc::new(Mutex::new(Some(close_tx)));

    close_existing_popup(&app, "auth-ea");

    let parsed_url = EA_LOGIN_URL
        .parse()
        .map_err(|e| format!("EA giriş URL hatası: {e}"))?;

    let nonce_for_load = nonce.clone();
    let token_url_owned = EA_TOKEN_URL.to_string();
    let popup = WebviewWindowBuilder::new(&app, "auth-ea", WebviewUrl::External(parsed_url))
        .title("EA App ile Güvenli Giriş (OAuth2)")
        .inner_size(560.0, 760.0)
        .center()
        .incognito(true)
        .on_navigation(|url| matches!(url.scheme(), "https" | "http"))
        .on_page_load(move |window, payload| {
            if payload.event() != PageLoadEvent::Finished {
                return;
            }
            let url_str = payload.url().as_str();
            if url_str.starts_with("https://accounts.ea.com/connect/auth")
                && url_str.contains("ORIGIN_JS_SDK")
            {
                let js = format!(
                    r#"
                    (function() {{
                        try {{
                            var txt = document.body ? document.body.innerText : '';
                            var data = JSON.parse(txt);
                            if (data && data.access_token) {{
                                window.location.replace('http://127.0.0.1:{port}/ea?nonce={nonce_for_load}&token=' + encodeURIComponent(data.access_token));
                            }} else if (data && data.error) {{
                                window.location.replace({login_url:?});
                            }}
                        }} catch (e) {{}}
                    }})();
                    "#,
                    login_url = EA_LOGIN_URL
                );
                let _ = window.eval(&js);
            } else if (url_str.starts_with("https://www.ea.com/")
                && !url_str.contains("/login")
                && !url_str.contains("signin"))
                || url_str.starts_with("https://myaccount.ea.com/")
            {
                // Login succeeded -> request OAuth token via official EA Nucleus session cookie
                let js = format!("window.location.replace({:?});", token_url_owned);
                let _ = window.eval(&js);
            }
        })
        .build()
        .map_err(|e| format!("EA giriş penceresi açılamadı: {e}"))?;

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
        _ = close_rx => return Err("EA giriş penceresi kullanıcı tarafından kapatıldı.".into()),
        _ = tokio::time::sleep(Duration::from_secs(240)) => {
            close_existing_popup(&app, "auth-ea");
            return Err("EA giriş süresi doldu.".into());
        }
    };

    close_existing_popup(&app, "auth-ea");

    let params = parse_query_params(&query_string);
    if params.get("nonce").map(|s| s.as_str()) != Some(nonce.as_str()) {
        return Err("EA OAuth güvenlik doğrulaması (nonce) uyuşmadı.".into());
    }
    params
        .get("token")
        .cloned()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "EA erişim jetonu alınamadı.".to_string())
}

/// Opens an isolated, incognito native WebView popup for official Battle.net Account login.
/// Once authenticated on `account.battle.net`, fetches the user's official games & classic games
/// directly from Blizzard's account APIs and transfers the JSON payload to Rust via loopback.
pub async fn run_battlenet_oauth_popup(app: AppHandle) -> Result<BattleNetWebSyncPayload, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Yerel Battle.net dinleyicisi başlatılamadı: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    let nonce = Uuid::new_v4().to_string();

    let (close_tx, close_rx) = oneshot::channel::<()>();
    let close_tx = Arc::new(Mutex::new(Some(close_tx)));

    close_existing_popup(&app, "auth-battlenet");

    let parsed_url = "https://account.battle.net/games"
        .parse()
        .map_err(|e| format!("Battle.net URL hatası: {e}"))?;

    let nonce_for_load = nonce.clone();
    let popup = WebviewWindowBuilder::new(&app, "auth-battlenet", WebviewUrl::External(parsed_url))
        .title("Blizzard Battle.net ile Güvenli Giriş")
        .inner_size(560.0, 760.0)
        .center()
        .incognito(true)
        .on_navigation(|url| matches!(url.scheme(), "https" | "http"))
        .on_page_load(move |window, payload| {
            if payload.event() != PageLoadEvent::Finished {
                return;
            }
            let url = payload.url();
            let is_bnet_host = url
                .host_str()
                .map(|h| h == "account.battle.net" || h.ends_with(".account.battle.net"))
                .unwrap_or(false);
            let path = url.path();
            if is_bnet_host && (path.starts_with("/games") || path.starts_with("/overview")) {
                let origin = format!(
                    "{}://{}",
                    url.scheme(),
                    url.host_str().unwrap_or("account.battle.net")
                );
                let js = format!(
                    r#"
                    (async function() {{
                        if (window.__glBnetSyncing) return;
                        window.__glBnetSyncing = true;
                        try {{
                            var accRes = await fetch('{origin}/api/', {{ credentials: 'include' }});
                            if (!accRes.ok) {{ window.__glBnetSyncing = false; return; }}
                            var account = await accRes.json();
                            if (!account || !account.authenticated) {{ window.__glBnetSyncing = false; return; }}
                            var gamesAndSubs = null;
                            var classicGames = null;
                            try {{
                                var gRes = await fetch('{origin}/api/games-and-subs', {{ credentials: 'include' }});
                                if (gRes.ok) gamesAndSubs = await gRes.json();
                            }} catch (e) {{}}
                            try {{
                                var cRes = await fetch('{origin}/api/classic-games', {{ credentials: 'include' }});
                                if (cRes.ok) classicGames = await cRes.json();
                            }} catch (e) {{}}
                            var bodyStr = JSON.stringify({{ account: account, gamesAndSubs: gamesAndSubs, classicGames: classicGames }});
                            var target = 'http://127.0.0.1:{port}/battlenet?nonce={nonce_for_load}';
                            try {{
                                await fetch(target, {{
                                    method: 'POST',
                                    headers: {{ 'Content-Type': 'text/plain;charset=UTF-8' }},
                                    body: bodyStr
                                }});
                            }} catch (err) {{
                                var form = document.createElement('form');
                                form.method = 'POST';
                                form.action = target;
                                var inp = document.createElement('input');
                                inp.type = 'hidden';
                                inp.name = 'payload';
                                inp.value = bodyStr;
                                form.appendChild(inp);
                                document.body.appendChild(form);
                                form.submit();
                            }}
                        }} catch (e) {{
                            window.__glBnetSyncing = false;
                        }}
                    }})();
                    "#
                );
                let _ = window.eval(&js);
            }
        })
        .build()
        .map_err(|e| format!("Battle.net giriş penceresi açılamadı: {e}"))?;

    let close_ref = Arc::clone(&close_tx);
    popup.on_window_event(move |ev| {
        if matches!(ev, WindowEvent::Destroyed) {
            if let Some(tx) = close_ref.lock().ok().and_then(|mut g| g.take()) {
                let _ = tx.send(());
            }
        }
    });

    let (query_string, body_text) = tokio::select! {
        res = wait_single_http_post_callback(listener) => res?,
        _ = close_rx => return Err("Battle.net giriş penceresi kullanıcı tarafından kapatıldı.".into()),
        _ = tokio::time::sleep(Duration::from_secs(240)) => {
            close_existing_popup(&app, "auth-battlenet");
            return Err("Battle.net giriş süresi doldu.".into());
        }
    };

    close_existing_popup(&app, "auth-battlenet");

    let params = parse_query_params(&query_string);
    if params.get("nonce").map(|s| s.as_str()) != Some(nonce.as_str()) {
        return Err("Battle.net güvenlik doğrulaması (nonce) uyuşmadı.".into());
    }

    let raw_json = if let Some(encoded) = body_text.strip_prefix("payload=") {
        let plus_fixed = encoded.replace('+', "%20");
        urlencoding::decode(&plus_fixed)
            .map(|c| c.into_owned())
            .unwrap_or(plus_fixed)
    } else {
        body_text
    };

    serde_json::from_str::<BattleNetWebSyncPayload>(&raw_json)
        .map_err(|e| format!("Battle.net kütüphane verisi ayrıştırılamadı: {e}"))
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

/// Receives a single HTTP POST callback (automatically answering CORS preflight OPTIONS)
/// and reads the full request body based on `Content-Length` (for larger JSON payloads like Battle.net).
async fn wait_single_http_post_callback(listener: TcpListener) -> Result<(String, String), String> {
    loop {
        let (mut socket, _) = listener
            .accept()
            .await
            .map_err(|e| format!("POST callback bağlantısı alınamadı: {e}"))?;

        let mut raw = Vec::with_capacity(16384);
        let mut tmp = [0u8; 8192];
        let mut header_end: Option<usize> = None;
        let mut content_length: usize = 0;

        loop {
            let n = socket
                .read(&mut tmp)
                .await
                .map_err(|e| format!("POST callback verisi okunamadı: {e}"))?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&tmp[..n]);
            if header_end.is_none() {
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    let headers_str = String::from_utf8_lossy(&raw[..pos]);
                    for line in headers_str.lines() {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                content_length = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                }
            }
            if let Some(he) = header_end {
                if raw.len() >= he + content_length || raw.len() > 2_000_000 {
                    break;
                }
            }
        }

        let he = header_end.unwrap_or(raw.len());
        let header_str = String::from_utf8_lossy(&raw[..he]);
        let first_line = header_str.lines().next().unwrap_or("");
        let mut parts = first_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");

        if method.eq_ignore_ascii_case("OPTIONS") {
            let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Private-Network: true\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
            continue;
        }

        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("").to_string();
        let body = String::from_utf8_lossy(&raw[he..]).to_string();

        let resp_body = "<html><body style='background:#0e141b;color:#e5eef7;font-family:Segoe UI,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh'><h3>Giris basarili! Pencere kapatiliyor...</h3></body></html>";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Private-Network: true\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            resp_body.len(),
            resp_body
        );
        let _ = socket.write_all(resp.as_bytes()).await;
        let _ = socket.shutdown().await;

        return Ok((query, body));
    }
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
