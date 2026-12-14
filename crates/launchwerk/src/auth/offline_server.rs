// Copyright (C) 2026 Santiagolxx, Notstaff and CubicLauncher contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Servidor Yggdrasil local para cuentas cracked con skin.
//!
//! authlib-injector redirige las llamadas de sesión del cliente a este
//! servidor efímero: responde el perfil con la propiedad `textures` firmada
//! y sirve el PNG desde `localhost`. Solo el jugador local ve la skin; en
//! servidores premium (`online-mode=true`) Mojang nunca registra el join.

use base64::Engine as _;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::EncodePublicKey;
use rsa::signature::{SignatureEncoding, Signer};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

#[derive(Clone)]
pub struct OfflineCharacter {
    pub uuid: Uuid,
    pub username: String,
    pub skin_png: Option<Vec<u8>>,
    pub cape_png: Option<Vec<u8>>,
    pub slim: bool,
}

struct ServerState {
    character: OfflineCharacter,
    texture_hash: Option<String>,
    cape_hash: Option<String>,
    public_key_pem: String,
    signing_key: SigningKey<Sha1>,
    root_url: String,
}

pub struct OfflineSkinServer {
    port: u16,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl OfflineSkinServer {
    pub async fn start(character: OfflineCharacter) -> Result<Self, String> {
        // Generar la clave es CPU-bound y puede tardar; no bloquear el runtime.
        let character = Arc::new(character);
        let (public_key_pem, signing_key) = tokio::task::spawn_blocking(|| {
            let mut rng = rsa::rand_core::OsRng;
            let key = rsa::RsaPrivateKey::new(&mut rng, 2048)
                .map_err(|e| format!("No se pudo generar la clave de firma: {e}"))?;
            // SubjectPublicKeyInfo (`BEGIN PUBLIC KEY`): es el formato que
            // Java/authlib-injector sabe parsear; el PKCS#1 lo rechaza.
            let pem = key
                .to_public_key()
                .to_public_key_pem(rsa::pkcs8::LineEnding::LF)
                .map_err(|e| format!("No se pudo exportar la clave pública: {e}"))?
                .to_string();
            Ok::<_, String>((pem, SigningKey::<Sha1>::new(key)))
        })
        .await
        .map_err(|e| format!("No se pudo generar la clave de firma: {e}"))??;

        let texture_hash = character
            .skin_png
            .as_deref()
            .map(|png| hex_encode(&Sha256::digest(png)));
        let cape_hash = character
            .cape_png
            .as_deref()
            .map(|png| hex_encode(&Sha256::digest(png)));

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("No se pudo abrir el servidor de skin local: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("No se pudo leer el puerto local: {e}"))?
            .port();

        let state = Arc::new(ServerState {
            texture_hash,
            cape_hash,
            public_key_pem,
            signing_key,
            root_url: format!("http://127.0.0.1:{port}"),
            character: Arc::unwrap_or_clone(character),
        });

        let task = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let state = state.clone();
                tokio::spawn(handle_connection(socket, state));
            }
        });

        Ok(Self {
            port,
            task: Some(task),
        })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub async fn shutdown(mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Drop for OfflineSkinServer {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn compact_uuid(uuid: &Uuid) -> String {
    uuid.simple().to_string()
}

fn textures_value(state: &ServerState, root_url: &str) -> String {
    let character = &state.character;
    let mut textures = serde_json::Map::new();
    if let Some(hash) = &state.texture_hash {
        let mut skin = serde_json::json!({
            "url": format!("{root_url}/textures/{hash}"),
        });
        if character.slim {
            skin["metadata"] = serde_json::json!({ "model": "slim" });
        }
        textures.insert("SKIN".to_string(), skin);
    }
    if let Some(hash) = &state.cape_hash {
        textures.insert(
            "CAPE".to_string(),
            serde_json::json!({ "url": format!("{root_url}/textures/{hash}") }),
        );
    }
    let payload = serde_json::json!({
        "timestamp": chrono_now_millis(),
        "profileId": compact_uuid(&character.uuid),
        "profileName": character.username,
        "textures": textures,
    });
    base64::engine::general_purpose::STANDARD
        .encode(serde_json::to_vec(&payload).unwrap_or_default())
}

fn chrono_now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn complete_profile(state: &ServerState, root_url: &str) -> serde_json::Value {
    let character = &state.character;
    let value = textures_value(state, root_url);
    let signature = base64::engine::general_purpose::STANDARD
        .encode(state.signing_key.sign(value.as_bytes()).to_vec());
    serde_json::json!({
        "id": compact_uuid(&character.uuid),
        "name": character.username,
        "properties": [{
            "name": "textures",
            "value": value,
            "signature": signature,
        }],
    })
}

fn metadata(state: &ServerState) -> serde_json::Value {
    serde_json::json!({
        "signaturePublickey": state.public_key_pem,
        "skinDomains": ["127.0.0.1", "localhost"],
        "meta": {
            "serverName": "PAPI LAUNCHER",
            "implementationName": "PAPI LAUNCHER",
            "implementationVersion": "1.0",
            "feature": { "non_email_login": true },
        },
    })
}

fn route(
    state: &ServerState,
    method: &str,
    raw_path: &str,
    body: &[u8],
) -> (u16, &'static str, Vec<u8>, Vec<(&'static str, String)>) {
    let root_url = &state.root_url;
    let (path, query) = raw_path.split_once('?').unwrap_or((raw_path, ""));
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    let json = |status: u16, reason: &'static str, value: serde_json::Value| {
        (
            status,
            reason,
            serde_json::to_vec(&value).unwrap_or_default(),
            vec![("Content-Type", "application/json".to_string())],
        )
    };
    let empty = |status: u16, reason: &'static str| (status, reason, Vec::new(), vec![]);

    match (method, segments.as_slice()) {
        ("GET", []) => json(200, "OK", metadata(state)),
        ("GET", ["status"]) => json(
            200,
            "OK",
            serde_json::json!({
                "user.count": 1,
                "token.count": 0,
                "pendingAuthentication.count": 0,
            }),
        ),
        ("POST", ["sessionserver", "session", "minecraft", "join"]) => empty(204, "No Content"),
        ("GET", ["sessionserver", "session", "minecraft", "hasJoined"]) => {
            let username = query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == "username")
                .map(|(_, value)| value);
            match username {
                Some(name) if name.eq_ignore_ascii_case(&state.character.username) => {
                    json(200, "OK", complete_profile(state, root_url))
                }
                _ => empty(204, "No Content"),
            }
        }
        ("GET", ["sessionserver", "session", "minecraft", "profile", id]) => {
            if id.eq_ignore_ascii_case(&compact_uuid(&state.character.uuid)) {
                json(200, "OK", complete_profile(state, root_url))
            } else {
                empty(204, "No Content")
            }
        }
        ("POST", ["api", "profiles", "minecraft"]) => {
            let names: Vec<String> = serde_json::from_slice(body).unwrap_or_default();
            let profiles: Vec<serde_json::Value> = names
                .iter()
                .filter(|name| name.eq_ignore_ascii_case(&state.character.username))
                .map(|_| {
                    serde_json::json!({
                        "id": compact_uuid(&state.character.uuid),
                        "name": state.character.username,
                    })
                })
                .collect();
            json(200, "OK", serde_json::Value::Array(profiles))
        }
        ("GET", ["textures", hash])
            if state.texture_hash.as_deref() == Some(*hash)
                || state.cape_hash.as_deref() == Some(*hash) =>
        {
            (
                200,
                "OK",
                if state.texture_hash.as_deref() == Some(*hash) {
                    state.character.skin_png.clone().unwrap_or_default()
                } else {
                    state.character.cape_png.clone().unwrap_or_default()
                },
                vec![
                    ("Content-Type", "image/png".to_string()),
                    ("ETag", format!("\"{hash}\"")),
                    ("Cache-Control", "max-age=2592000, public".to_string()),
                ],
            )
        }
        _ => empty(404, "Not Found"),
    }
}

async fn handle_connection(mut socket: TcpStream, state: Arc<ServerState>) {
    let Ok(Some((head, _rest))) = read_request_head(&mut socket).await else {
        return;
    };
    let mut lines = head.lines();
    let Some(request_line) = lines.next() else {
        return;
    };
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return;
    };
    let content_length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);

    let mut body = Vec::new();
    if content_length > 0 {
        body = vec![0u8; content_length.min(1024 * 1024)];
        if socket.read_exact(&mut body).await.is_err() {
            return;
        }
    }

    let (status, reason, payload, headers) = route(&state, method, path, &body);
    let mut response = format!("HTTP/1.1 {status} {reason}\r\n").into_bytes();
    for (name, value) in headers {
        response.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
    }
    response.extend_from_slice(format!("Content-Length: {}\r\n", payload.len()).as_bytes());
    response.extend_from_slice(b"Connection: close\r\n\r\n");
    response.extend_from_slice(&payload);
    let _ = socket.write_all(&response).await;
}

async fn read_request_head(socket: &mut TcpStream) -> std::io::Result<Option<(String, Vec<u8>)>> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = find_header_end(&buffer) {
            let head = String::from_utf8_lossy(&buffer[..end]).to_string();
            return Ok(Some((head, buffer[end + 4..].to_vec())));
        }
        if buffer.len() > 16 * 1024 {
            return Ok(None);
        }
        match socket.read(&mut chunk).await? {
            0 => return Ok(None),
            read => buffer.extend_from_slice(&chunk[..read]),
        }
    }
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .or_else(|| buffer.windows(2).position(|window| window == b"\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1v15::VerifyingKey;
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;
    use tokio::io::AsyncWriteExt;

    async fn request(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();
        String::from_utf8_lossy(&response).to_string()
    }

    #[tokio::test]
    async fn sirve_perfil_firmado_y_textura() {
        let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
        let server = OfflineSkinServer::start(OfflineCharacter {
            uuid: Uuid::parse_str("11111111-2222-3333-4444-555555555555").unwrap(),
            username: "Steve".to_string(),
            skin_png: Some(png.clone()),
            cape_png: Some(b"cape-fake".to_vec()),
            slim: true,
        })
        .await
        .unwrap();
        let port = server.port;

        let profile_response = request(
            port,
            "GET /sessionserver/session/minecraft/profile/11111111222233334444555555555555 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(profile_response.contains("200"), "{profile_response}");
        let body = profile_response
            .split("\r\n\r\n")
            .nth(1)
            .expect("cuerpo JSON");
        let profile: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(profile["name"], "Steve");
        let property = &profile["properties"][0];
        assert_eq!(property["name"], "textures");

        let decoded = base64::engine::general_purpose::STANDARD
            .decode(property["value"].as_str().unwrap())
            .unwrap();
        let textures: serde_json::Value = serde_json::from_slice(&decoded).unwrap();
        assert_eq!(textures["textures"]["SKIN"]["metadata"]["model"], "slim");
        let skin_url = textures["textures"]["SKIN"]["url"].as_str().unwrap();
        assert!(skin_url.contains("/textures/"), "{skin_url}");
        let cape_url = textures["textures"]["CAPE"]["url"].as_str().unwrap();
        assert!(cape_url.contains("/textures/"), "{cape_url}");
        assert_ne!(cape_url, skin_url);

        // La firma verifica contra la clave pública del metadata.
        let metadata_response = request(
            port,
            "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        )
        .await;
        let metadata_body = metadata_response.split("\r\n\r\n").nth(1).unwrap();
        let metadata_json: serde_json::Value = serde_json::from_str(metadata_body).unwrap();
        let pem = metadata_json["signaturePublickey"].as_str().unwrap();
        // authlib-injector/Java solo parsea SubjectPublicKeyInfo.
        assert!(pem.starts_with("-----BEGIN PUBLIC KEY-----"), "{pem}");
        let public_key = rsa::RsaPublicKey::from_public_key_pem(pem).unwrap();
        let signature_bytes = base64::engine::general_purpose::STANDARD
            .decode(property["signature"].as_str().unwrap())
            .unwrap();
        let signature = rsa::pkcs1v15::Signature::try_from(signature_bytes.as_slice()).unwrap();
        VerifyingKey::<Sha1>::new(public_key)
            .verify(property["value"].as_str().unwrap().as_bytes(), &signature)
            .unwrap();

        let hash = skin_url.rsplit('/').next().unwrap();
        let texture_response = request(
            port,
            &format!(
                "GET /textures/{hash} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(texture_response.contains("200"), "{texture_response}");
        assert!(texture_response.ends_with("fake"));

        let cape_hash = cape_url.rsplit('/').next().unwrap();
        let cape_response = request(
            port,
            &format!(
                "GET /textures/{cape_hash} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(cape_response.contains("200"), "{cape_response}");
        assert!(cape_response.ends_with("cape-fake"));

        let unknown = request(
            port,
            "GET /sessionserver/session/minecraft/hasJoined?username=Alex HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(unknown.contains("204"), "{unknown}");

        server.shutdown().await;
    }
}
