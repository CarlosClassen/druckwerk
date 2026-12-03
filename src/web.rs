// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    log,
    render::{self, Job, Template},
    usb,
};
use anyhow::{anyhow, bail, ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Read,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Request, Response, Server};
#[derive(Deserialize)]
struct Print {
    #[serde(flatten)]
    job: Job,
    #[serde(default)]
    confirm: bool,
    #[serde(default = "one")]
    copies: u8,
    #[serde(default)]
    cut: usb::CutMode,
}
fn one() -> u8 {
    1
}
#[derive(Deserialize)]
struct Archive {
    id: String,
    archived: bool,
}
#[derive(Deserialize)]
struct Save {
    template: Template,
    #[serde(default)]
    overwrite: bool,
}
fn head(r: &Request, name: &'static str) -> Option<String> {
    r.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str().to_string())
}
fn respond(r: Request, code: u16, kind: &str, data: Vec<u8>) {
    respond_cookie(r, code, kind, data, None)
}
fn respond_cookie(r: Request, code: u16, kind: &str, data: Vec<u8>, cookie: Option<&str>) {
    let mut resp = Response::from_data(data).with_status_code(code);
    for (k,v) in [("Content-Type",kind),("Cache-Control","no-store"),("X-Content-Type-Options","nosniff"),("X-Frame-Options","DENY"),("Referrer-Policy","no-referrer"),("Content-Security-Policy","default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")]{resp.add_header(Header::from_bytes(k.as_bytes(),v.as_bytes()).expect("fixed header"));}
    if kind == "application/x-ndjson" {
        resp.add_header(
            Header::from_bytes(
                &b"Content-Disposition"[..],
                &b"attachment; filename=druckwerk-journal.jsonl"[..],
            )
            .expect("fixed header"),
        );
    }
    if let Some(value) = cookie {
        resp.add_header(
            Header::from_bytes(&b"Set-Cookie"[..], value.as_bytes()).expect("fixed cookie"),
        );
    }
    let _ = r.respond(resp);
}
fn json_response(r: Request, code: u16, v: Value) {
    respond(r, code, "application/json", v.to_string().into_bytes())
}
fn equal(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for (i, &v) in b.iter().enumerate() {
        diff |= (v ^ a.get(i).copied().unwrap_or(0)) as usize;
    }
    diff == 0
}
fn auth(header: Option<&str>, password: &str) -> bool {
    let Some(header) = header else {
        return false;
    };
    let Some((scheme, value)) = header.split_once(' ') else {
        return false;
    };
    if scheme.eq_ignore_ascii_case("basic") {
        if let Ok(bytes) = STANDARD.decode(value) {
            return equal(&bytes, format!("druckwerk:{password}").as_bytes());
        }
    } else if scheme.eq_ignore_ascii_case("bearer") {
        return equal(value.as_bytes(), password.as_bytes());
    }
    false
}
fn body(r: &mut Request) -> Result<Vec<u8>> {
    ensure!(
        head(r, "X-Druckwerk-Request").as_deref() == Some("1"),
        "X-Druckwerk-Request: 1 required"
    );
    ensure!(
        head(r, "Content-Type").is_some_and(|s| s
            .split(';')
            .next()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))),
        "JSON required"
    );
    let mut b = vec![];
    r.as_reader().take(65537).read_to_end(&mut b)?;
    ensure!(b.len() <= 65536, "Request too large");
    Ok(b)
}
fn preview_result((a, mut m): (render::Raster, Value)) -> Result<Value> {
    m["png"] = json!(STANDARD.encode(a.png()?));
    Ok(m)
}
fn api(r: &mut Request) -> Result<Value> {
    let url = r.url().to_owned();
    if r.method() == &Method::Get {
        return match url.as_str() {
            "/api/templates" => render::template_catalog(),
            "/api/openapi" => Ok(serde_json::from_str(include_str!("../openapi.json"))?),
            "/api/printers" => usb::discover(),
            "/api/version" => Ok(
                json!({"version":env!("CARGO_PKG_VERSION"),"api":1,"models":crate::printer::catalog()}),
            ),
            _ => bail!("Unknown GET endpoint"),
        };
    }
    ensure!(r.method() == &Method::Post, "POST required");
    let b = body(r)?;
    log::event(
        "info",
        "API",
        format!("Body: {}", String::from_utf8_lossy(&b)),
    );
    match url.as_str() {
        "/api/preview" => {
            let j: Job = serde_json::from_slice(&b)?;
            log::event("info", "RENDER", format!("Rendering {}", j.template));
            preview_result(render::render(&j)?)
        }
        "/api/status" => usb::status(false),
        "/api/print" | "/api/dry-run" => {
            let j: Print = serde_json::from_slice(&b)?;
            ensure!((1..=20).contains(&j.copies), "Copies must be 1-20");
            let dry = url == "/api/dry-run";
            ensure!(dry || j.confirm, "Physical print requires confirm: true");
            log::event(
                "info",
                "RENDER",
                format!("Rendering {} / {} copies", j.job.template, j.copies),
            );
            let (a, mut m) = render::render(&j.job)?;
            if dry {
                m["status"] = json!("dry-run");
                m["copies"] = json!(j.copies);
                m["cut_mode"] = json!(j.cut);
                m["cut_plan"] = usb::cut_plan(j.cut, j.copies)?;
                Ok(m)
            } else {
                usb::print(&a, m, j.copies, j.cut)
            }
        }
        "/api/templates/preview" => {
            let t: Template = serde_json::from_slice(&b)?;
            preview_result(render::draft(&t)?)
        }
        "/api/templates/archive" => {
            let a: Archive = serde_json::from_slice(&b)?;
            render::set_archived(&a.id, a.archived)
        }
        "/api/templates/save" => {
            let s: Save = serde_json::from_slice(&b)?;
            render::save_template(&s.template, s.overwrite)
        }
        _ => bail!("Unknown endpoint"),
    }
}
const SESSION_COOKIE: &str = "druckwerk_session";
const SESSION_SECONDS: u64 = 12 * 60 * 60;
const LOGIN_WINDOW: Duration = Duration::from_secs(60);
const MAX_FAILURES: usize = 8;
#[derive(Default)]
struct Sessions {
    tokens: HashMap<String, Instant>,
    failures: Vec<Instant>,
}
impl Sessions {
    fn prune(&mut self, now: Instant) {
        self.tokens.retain(|_, expiry| *expiry > now);
        self.failures
            .retain(|t| now.saturating_duration_since(*t) < LOGIN_WINDOW);
    }
    fn valid(&mut self, token: Option<&str>, now: Instant) -> bool {
        self.prune(now);
        token.is_some_and(|t| self.tokens.contains_key(t))
    }
    fn issue(&mut self, now: Instant) -> String {
        self.prune(now);
        if self.tokens.len() >= 64 {
            if let Some(old) = self
                .tokens
                .iter()
                .min_by_key(|(_, expiry)| **expiry)
                .map(|(key, _)| key.clone())
            {
                self.tokens.remove(&old);
            }
        }
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        let token = bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join("");
        self.tokens
            .insert(token.clone(), now + Duration::from_secs(SESSION_SECONDS));
        token
    }
}
fn cookie_token(header: Option<&str>) -> Option<&str> {
    header?
        .split(';')
        .filter_map(|v| v.trim().split_once('='))
        .find(|(k, _)| *k == SESSION_COOKIE)
        .map(|(_, v)| v)
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn session_cookie(token: &str, age: u64) -> String {
    format!("{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}")
}
struct Config {
    host: String,
    alt: String,
    password: String,
    sessions: Mutex<Sessions>,
}
#[derive(Deserialize)]
struct Login {
    password: String,
}
fn login(mut req: Request, cfg: &Config) {
    let candidate = body(&mut req).and_then(|b| Ok(serde_json::from_slice::<Login>(&b)?));
    let Ok(candidate) = candidate else {
        json_response(req, 400, json!({"error":"Invalid login request"}));
        return;
    };
    let mut sessions = cfg.sessions.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    sessions.prune(now);
    if sessions.failures.len() >= MAX_FAILURES {
        drop(sessions);
        json_response(
            req,
            429,
            json!({"error":"Too many attempts. Try again in a minute."}),
        );
        return;
    }
    if !equal(candidate.password.as_bytes(), cfg.password.as_bytes()) {
        sessions.failures.push(now);
        drop(sessions);
        log::event("error", "AUTH", "Browser login rejected");
        json_response(req, 401, json!({"error":"Incorrect password"}));
        return;
    }
    let old = head(&req, "Cookie");
    if let Some(token) = cookie_token(old.as_deref()) {
        sessions.tokens.remove(token);
    }
    let token = sessions.issue(now);
    drop(sessions);
    log::event("info", "AUTH", "Browser login successful");
    let cookie = session_cookie(&token, SESSION_SECONDS);
    respond_cookie(
        req,
        200,
        "application/json",
        b"{\"ok\":true}".to_vec(),
        Some(&cookie),
    );
}
fn logout(mut req: Request, cfg: &Config) {
    if body(&mut req).is_err() {
        json_response(req, 400, json!({"error":"Invalid logout request"}));
        return;
    }
    let header = head(&req, "Cookie");
    if let Some(token) = cookie_token(header.as_deref()) {
        cfg.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tokens
            .remove(token);
    }
    log::event("info", "AUTH", "Browser logout");
    let cookie = session_cookie("", 0);
    respond_cookie(
        req,
        200,
        "application/json",
        b"{\"ok\":true}".to_vec(),
        Some(&cookie),
    );
}

fn handle(mut req: Request, cfg: &Config) {
    let valid_host = head(&req, "Host").is_some_and(|h| h == cfg.host || h == cfg.alt);
    if !valid_host {
        json_response(req, 403, json!({"error":"Invalid Host"}));
        return;
    }
    if head(&req, "Origin")
        .is_some_and(|o| o != format!("http://{}", cfg.host) && o != format!("http://{}", cfg.alt))
    {
        json_response(req, 403, json!({"error":"Invalid Origin"}));
        return;
    }
    let url = req.url().to_owned();
    if req.method() == &Method::Post && url == "/auth/login" {
        login(req, cfg);
        return;
    }
    if req.method() == &Method::Post && url == "/auth/logout" {
        logout(req, cfg);
        return;
    }
    let cookie = head(&req, "Cookie");
    let browser = cfg
        .sessions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .valid(cookie_token(cookie.as_deref()), Instant::now());
    if req.method() == &Method::Get && (url == "/" || url == "/login") {
        let page = if browser {
            include_bytes!("studio.html").as_slice()
        } else {
            include_bytes!("login.html").as_slice()
        };
        respond(req, 200, "text/html; charset=utf-8", page.to_vec());
        return;
    }
    if !browser
        && (head(&req, "Sec-Fetch-Site").is_some()
            || !auth(head(&req, "Authorization").as_deref(), &cfg.password))
    {
        log::event(
            "error",
            "AUTH",
            "Rejected unauthenticated API request (credentials omitted)",
        );
        json_response(req, 401, json!({"error":"Authentication required"}));
        return;
    }
    if req.method() == &Method::Get && url == "/api/logs/export" {
        respond(req, 200, "application/x-ndjson", log::export());
        return;
    }
    if req.method() == &Method::Get && (url == "/api/logs" || url.starts_with("/api/logs?after=")) {
        let after = url
            .strip_prefix("/api/logs?after=")
            .unwrap_or("0")
            .parse::<u64>();
        match after {
            Ok(n) => json_response(req, 200, log::read(n)),
            Err(_) => json_response(req, 400, json!({"error":"Invalid log cursor"})),
        }
        return;
    }
    let (_scope, id) = log::Scope::new();
    log::event(
        "info",
        "API",
        format!(
            "{} {}",
            req.method().as_str(),
            url.split('?').next().unwrap_or("/")
        ),
    );
    match api(&mut req) {
        Ok(mut v) => {
            v["request_id"] = json!(id);
            let mut summary = v.clone();
            if let Some(obj) = summary.as_object_mut() {
                if obj.remove("png").is_some() {
                    obj.insert("png".into(), json!("[base64 PNG omitted]"));
                }
                if let Some(archived) = obj.remove("archived_templates") {
                    obj.insert(
                        "archived_count".into(),
                        json!(archived.as_array().map(|a| a.len()).unwrap_or(0)),
                    );
                }
                if let Some(templates) = obj.remove("templates") {
                    obj.insert(
                        "template_count".into(),
                        json!(templates.as_array().map(|a| a.len()).unwrap_or(0)),
                    );
                }
            }
            log::event("info", "API", format!("200 {summary}"));
            json_response(req, 200, v)
        }
        Err(e) => {
            let error = format!("{e:#}");
            log::event("error", "API", format!("400 {error}"));
            json_response(req, 400, json!({"error":error,"request_id":id}))
        }
    }
}
pub fn serve(port: u16) -> Result<()> {
    ensure!(port > 0, "Port must be nonzero");
    let host = format!("127.0.0.1:{port}");
    let alt = format!("localhost:{port}");
    let (password, generated) = match std::env::var("DRUCKWERK_PASSWORD") {
        Ok(s) => (s, false),
        Err(std::env::VarError::NotPresent) => {
            let mut bytes = [0u8; 24];
            rand::rngs::OsRng.fill_bytes(&mut bytes);
            (
                bytes
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<Vec<_>>()
                    .join(""),
                true,
            )
        }
        Err(e) => return Err(e.into()),
    };
    ensure!(
        (12..=256).contains(&password.len()) && password.bytes().all(|b| b.is_ascii_graphic()),
        "DRUCKWERK_PASSWORD must be 12-256 printable ASCII characters without spaces"
    );
    let server = Arc::new(Server::http(&host).map_err(|e| anyhow!("Cannot bind {host}: {e}"))?);
    let cfg = Arc::new(Config {
        host: host.clone(),
        alt,
        password,
        sessions: Mutex::new(Sessions::default()),
    });
    log::start_disk();
    eprintln!("DRUCKWERK / http://{host} / password login");
    if generated {
        eprintln!("Temporary password (not in web journal): {}", cfg.password);
    }
    log::event(
        "info",
        "SYSTEM",
        "HTTP API ready / loopback only / password required / browser sessions",
    );
    let mut workers = vec![];
    for _ in 0..4 {
        let server = server.clone();
        let cfg = cfg.clone();
        workers.push(thread::spawn(move || {
            while let Ok(req) = server.recv() {
                handle(req, &cfg);
            }
        }));
    }
    for w in workers {
        w.join().map_err(|_| anyhow!("HTTP worker panicked"))?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_password() {
        let p = "example-password";
        let b = format!("Basic {}", STANDARD.encode(format!("druckwerk:{p}")));
        assert!(auth(Some(&b), p));
        assert!(auth(Some("Bearer example-password"), p));
        assert!(!auth(Some("Bearer wrong"), p));
        assert!(!auth(None, p));
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;
    #[test]
    fn token_expiry_and_revocation() {
        let mut sessions = Sessions::default();
        let now = Instant::now();
        let a = sessions.issue(now);
        let b = sessions.issue(now);
        assert_ne!(a, b);
        assert_eq!(a.len(), 64);
        assert!(sessions.valid(Some(&a), now));
        sessions.tokens.remove(&a);
        assert!(!sessions.valid(Some(&a), now));
        assert!(!sessions.valid(Some(&b), now + Duration::from_secs(SESSION_SECONDS)));
    }
    #[test]
    fn cookies_are_opaque_and_private() {
        let token = "a".repeat(64);
        let value = format!("other=1; {SESSION_COOKIE}={token}");
        assert_eq!(cookie_token(Some(&value)), Some(token.as_str()));
        assert_eq!(cookie_token(Some("druckwerk_session=bad")), None);
        let c = session_cookie(&token, SESSION_SECONDS);
        assert!(c.contains("HttpOnly; SameSite=Strict"));
        assert!(session_cookie("", 0).contains("Max-Age=0"));
    }
    #[test]
    fn bounded_sessions_and_failure_window() {
        let mut sessions = Sessions::default();
        let now = Instant::now();
        for _ in 0..70 {
            sessions.issue(now);
        }
        assert_eq!(sessions.tokens.len(), 64);
        sessions.failures.push(now);
        sessions.prune(now + LOGIN_WINDOW);
        assert!(sessions.failures.is_empty());
    }
}
