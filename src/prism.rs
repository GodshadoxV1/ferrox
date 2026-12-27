//! Pont vers Prism, gestionnaire de téléchargements (github.com/FortoGraphy/prism-download-manager).
//!
//! Prism ouvre un serveur HTTP sur la boucle locale et note son port et son jeton dans `ipc.json`.
//! `/v1/message` est l'entrée de son extension de navigateur : Ferrox y confie un téléchargement.
//! `/v1/control` sert au suivi ; Prism la garde fermée tant que l'utilisateur ne l'a pas autorisée.
//!
//! Tout est bloquant : à n'appeler que hors du fil d'interface.

use crate::downloads::{DlState, Download};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const MAX_ANSWER: u64 = 8 << 20;
/// Prism essaie le lien avant de répondre ; passé ce délai, Ferrox télécharge lui-même.
const PATIENCE: Duration = Duration::from_secs(8);

pub struct Prism {
    port: u16,
    token: String,
}

/// Ce que Ferrox sait du fichier au moment de le confier.
#[derive(Clone, Default)]
pub struct Order {
    pub url: String,
    pub final_url: String,
    pub name: String,
    pub referrer: String,
    pub cookies: String,
    pub agent: String,
    pub mime: String,
    pub size: i64,
}

pub enum Answer {
    /// Numéro du téléchargement chez Prism, s'il le donne.
    Taken(String),
    /// Prism laisse ce fichier au navigateur : trop petit, réservé au site…
    Left(&'static str),
}

fn data_dir() -> Option<PathBuf> {
    let env = |key| std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = env("PRISM_DATA_DIR") {
        return Some(dir);
    }
    if cfg!(target_os = "windows") {
        env("APPDATA").map(|d| d.join("Prism"))
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|d| d.join("Library/Application Support/Prism"))
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|d| d.join(".local/share"))).map(|d| d.join("prism"))
    }
}

/// Prism ouvert sur cet ordinateur. Un autre programme peut avoir repris son port : il doit d'abord
/// prouver qu'il connaît le jeton, avant de recevoir le jeton lui-même ou des cookies.
pub fn find() -> Option<Prism> {
    let info: Value = serde_json::from_slice(&fs::read(data_dir()?.join("ipc.json")).ok()?).ok()?;
    let prism = Prism { port: u16::try_from(info["port"].as_u64()?).ok()?, token: info["token"].as_str()?.into() };
    let mut challenge = [0; 32];
    getrandom::fill(&mut challenge).ok()?;
    let challenge = hex(&challenge);
    let head = format!("GET /v1/health HTTP/1.1\r\nX-Prism-Challenge: {challenge}\r\n");
    let answer = prism.send(&head, "", Duration::from_secs(2))?;
    let proof = hex(&hmac(prism.token.as_bytes(), format!("prism-ipc-health-v1:{challenge}").as_bytes()));
    (answer["proof"].as_str() == Some(&proof)).then_some(prism)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hmac(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha256::new().chain_update(block.map(|b| b ^ 0x36)).chain_update(message).finalize();
    Sha256::new().chain_update(block.map(|b| b ^ 0x5c)).chain_update(inner).finalize().into()
}

impl Prism {
    /// `head` : première ligne et en-têtes propres à la requête, chacun terminé par `\r\n`.
    fn send(&self, head: &str, body: &str, wait: Duration) -> Option<Value> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(1)).ok()?;
        stream.set_read_timeout(Some(wait)).ok()?;
        stream.set_write_timeout(Some(wait)).ok()?;
        let port = self.port;
        let size = body.len();
        write!(stream, "{head}Host: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}")
            .ok()?;
        let mut answer = Vec::new();
        stream.take(MAX_ANSWER).read_to_end(&mut answer).ok()?;
        let split = answer.windows(4).position(|w| w == b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&answer[..split]).to_ascii_lowercase();
        let body = &answer[split + 4..];
        if head.contains("transfer-encoding: chunked") {
            serde_json::from_slice(&unchunk(body)?).ok()
        } else {
            serde_json::from_slice(body).ok()
        }
    }

    fn post(&self, path: &str, body: &Value, wait: Duration) -> Option<Value> {
        let token = &self.token;
        let head =
            format!("POST {path} HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\n");
        self.send(&head, &body.to_string(), wait)
    }

    pub fn hand_over(&self, order: &Order) -> Option<Answer> {
        let limit = SystemTime::now() + PATIENCE - Duration::from_millis(500);
        let answer = self.post(
            "/v1/message",
            &json!({
                "type": "download", "url": order.url, "finalUrl": order.final_url, "filename": order.name,
                "referrer": order.referrer, "pageUrl": order.referrer, "cookies": order.cookies,
                "finalUrlCookies": order.cookies, "userAgent": order.agent, "mime": order.mime,
                "fileSize": order.size.max(0), "source": "capture", "holdToCapture": false,
                "deadline": limit.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64,
            }),
            PATIENCE,
        )?;
        if answer["accepted"] == true {
            return Some(Answer::Taken(answer["downloadId"].as_str().unwrap_or_default().into()));
        }
        Some(Answer::Left(match answer["reason"].as_str() {
            Some("minSize") => "fichier plus petit que le minimum réglé dans Prism",
            Some("browserOnly") => "le site n’accepte que le navigateur",
            Some("holdToCapture") => "Prism est réglé pour n’agir que sur demande",
            Some("late") => "Prism a répondu trop tard",
            _ => "refusé par Prism",
        }))
    }

    /// Le suivi est autorisé dans Prism.
    pub fn follows(&self) -> bool {
        self.control(&json!({"type": "info"})).is_some_and(|a| a["enabled"] == true)
    }

    fn control(&self, message: &Value) -> Option<Value> {
        self.post("/v1/control", message, Duration::from_secs(5))
    }

    /// `pause`, `resume` ou `remove`.
    pub fn order(&self, what: &str, id: &str) -> bool {
        self.control(&json!({"type": what, "ids": [id]})).is_some_and(|a| a["ok"] == true)
    }

    /// État des téléchargements suivis. Rien si Prism ne répond pas.
    pub fn state(&self, ids: &[String]) -> Option<Vec<Download>> {
        let answer = self.control(&json!({"type": "list", "status": "all", "limit": 500}))?;
        (answer["ok"] == true).then(|| read(&answer, ids))
    }
}

fn read(answer: &Value, ids: &[String]) -> Vec<Download> {
    let list = ["downloads", "items", "list"].iter().find_map(|k| answer[*k].as_array());
    let known = |d: &&Value| d["id"].as_str().is_some_and(|id| ids.iter().any(|i| i == id));
    let list = list.into_iter().flatten().filter(known);
    list.map(|d| {
        let text = |key: &str| d[key].as_str().unwrap_or_default().to_owned();
        let number = |key: &str| d[key].as_f64().unwrap_or(0.0) as i64;
        let path = text("path");
        Download {
            prism: text("id"),
            url: text("url"),
            path: if path.is_empty() { PathBuf::from(text("folder")).join(text("fileName")) } else { path.into() },
            received: number("downloaded"),
            total: number("size"),
            speed: number("speed"),
            state: match d["status"].as_str() {
                Some("completed") => DlState::Done,
                Some("failed") => DlState::Failed,
                Some("paused" | "idle") => DlState::Paused,
                _ => DlState::Running,
            },
            error: text("error"),
            ..Download::default()
        }
    })
    .collect()
}

fn unchunk(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let end = body.windows(2).position(|w| w == b"\r\n")?;
        let size = std::str::from_utf8(&body[..end]).ok()?.split(';').next()?.trim();
        let size = usize::from_str_radix(size, 16).ok()?;
        if size == 0 {
            return Some(out);
        }
        out.extend(body.get(end + 2..)?.get(..size)?);
        body = body.get(end + 2 + size + 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_the_reference() {
        // RFC 4231, cas 2.
        let sum = hmac(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(hex(&sum), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn answers_are_read() {
        assert_eq!(unchunk(b"3\r\n{\"a\r\n4;x\r\n\":1}\r\n0\r\n\r\n").unwrap(), b"{\"a\":1}");
        assert!(unchunk(b"ffffffffffffffff\r\nx").is_none() && unchunk(b"9\r\nabc\r\n").is_none());
        let answer = json!({"downloads": [{"id": "a", "status": "paused", "fileName": "x.zip", "folder": "/t", "size": 10}, {"id": "b"}]});
        let list = read(&answer, &["a".into()]);
        assert_eq!((list.len(), list[0].state, list[0].path.clone()), (1, DlState::Paused, PathBuf::from("/t/x.zip")));
    }
}
