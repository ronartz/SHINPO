pub mod backend;
pub mod config;
pub mod framing;
pub mod policy;
pub mod protocol;
pub mod registration;

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use backend::BackendClient;
use config::{HostConfig, HostPaths};
use policy::{PolicySource, PolicyStore};
use protocol::{error_response, ok_response, NativeRequest, NativeResponse};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

pub const PROTOCOL_VERSION: u8 = 1;
pub const MAX_NATIVE_MESSAGE_BYTES: usize = 1_048_576;
const DESKTOP_PRESENCE_MAX_AGE_MS: u64 = 8_000;
// Chromium can suspend its extension worker between supported 30-second alarm
// ticks, so allow two ticks plus scheduling jitter before expiring it.
const BROWSER_PRESENCE_MAX_AGE_MS: u64 = 65_000;

fn desktop_presence_path(paths: &HostPaths) -> std::path::PathBuf {
    paths.state_dir.join("desktop-presence.json")
}

fn browser_presence_path(paths: &HostPaths) -> std::path::PathBuf {
    paths.state_dir.join("browser-presence.json")
}

fn write_presence(path: &Path, timestamp: u64) -> Result<(), HostError> {
    config::atomic_write_json(path, &timestamp)
}

fn presence_is_fresh(path: &Path, now: u64, max_age_ms: u64) -> bool {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<u64>(&bytes).ok())
        .is_some_and(|timestamp| timestamp <= now && now - timestamp <= max_age_ms)
}

/// Refreshes the desktop presence lease read by the native messaging host.
pub fn record_desktop_presence(paths: &HostPaths) -> Result<(), HostError> {
    paths.secure_directories()?;
    write_presence(&desktop_presence_path(paths), now_ms())
}

/// Reports whether the desktop has refreshed its local presence lease recently.
pub fn desktop_is_present(paths: &HostPaths) -> bool {
    presence_is_fresh(
        &desktop_presence_path(paths),
        now_ms(),
        DESKTOP_PRESENCE_MAX_AGE_MS,
    )
}

/// Reports whether the extension has contacted its native host recently.
pub fn browser_is_present(paths: &HostPaths) -> bool {
    presence_is_fresh(
        &browser_presence_path(paths),
        now_ms(),
        BROWSER_PRESENCE_MAX_AGE_MS,
    )
}

#[derive(Debug, Error)]
pub enum HostError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("configuration error: {0}")]
    Config(String),
    #[error("authentication failed")]
    Authentication,
    #[error("invalid request: {0}")]
    InvalidRequest(String),
    #[error("policy error: {0}")]
    Policy(String),
    #[error("backend error: {0}")]
    Backend(String),
}

impl HostError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "IO_ERROR",
            Self::Json(_) => "INVALID_JSON",
            Self::Config(_) => "CONFIG_ERROR",
            Self::Authentication => "AUTHENTICATION_FAILED",
            Self::InvalidRequest(_) => "INVALID_REQUEST",
            Self::Policy(_) => "POLICY_ERROR",
            Self::Backend(_) => "BACKEND_ERROR",
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializationResult {
    pub created: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pairing_code: Option<String>,
    pub config_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialUpdate {
    pub base_url: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub access_token_expires_at_ms: Option<u64>,
    pub review_url: Option<String>,
}

pub fn initialize_installation(paths: &HostPaths) -> Result<InitializationResult, HostError> {
    paths.secure_directories()?;
    if paths.config.exists() {
        HostConfig::load(paths)?;
        return Ok(InitializationResult {
            created: false,
            pairing_code: None,
            config_path: paths.config.display().to_string(),
        });
    }

    let (config, pairing_code) = HostConfig::new_installation();
    config.save(paths)?;
    PolicyStore::new(paths.clone()).clear()?;
    Ok(InitializationResult {
        created: true,
        pairing_code: Some(pairing_code),
        config_path: paths.config.display().to_string(),
    })
}

pub fn rotate_pairing(paths: &HostPaths) -> Result<String, HostError> {
    let mut config = HostConfig::load(paths)?;
    let pairing_code = config.rotate_pairing();
    config.save(paths)?;
    PolicyStore::new(paths.clone()).clear()?;
    Ok(pairing_code)
}

pub fn configure_backend(paths: &HostPaths, update: CredentialUpdate) -> Result<(), HostError> {
    let mut config = HostConfig::load(paths)?;
    config.set_backend(update)?;
    config.save(paths)
}

pub fn publish_policy(paths: &HostPaths, snapshot: Value) -> Result<Value, HostError> {
    let config = HostConfig::load(paths)?;
    PolicyStore::new(paths.clone()).apply_snapshot(
        snapshot,
        PolicySource::Desktop,
        config.max_lease_seconds,
        now_ms(),
    )
}

pub fn clear_session(paths: &HostPaths) -> Result<(), HostError> {
    PolicyStore::new(paths.clone()).clear()
}

pub fn clear_credentials(paths: &HostPaths) -> Result<(), HostError> {
    let mut config = HostConfig::load(paths)?;
    config.backend = None;
    config.save(paths)?;
    clear_session(paths)
}

/// Clears session state and credentials, then invalidates every previously paired
/// browser. The new pairing value is deliberately discarded; an explicit
/// `rotate-pairing` is required before pairing again.
pub fn disconnect_installation(paths: &HostPaths) -> Result<(), HostError> {
    let mut config = HostConfig::load(paths)?;
    config.backend = None;
    let _discarded_pairing_code = config.rotate_pairing();
    config.save(paths)?;
    clear_session(paths)
}

pub fn run_native_loop<R: Read, W: Write>(
    paths: HostPaths,
    reader: &mut R,
    writer: &mut W,
) -> Result<(), HostError> {
    let mut service = NativeHostService::load(paths)?;
    while let Some(request) = framing::read_message(reader, MAX_NATIVE_MESSAGE_BYTES)? {
        let response = match serde_json::from_slice::<NativeRequest>(&request) {
            Ok(parsed) => service.handle(parsed),
            Err(error) => error_response(
                None,
                "INVALID_JSON",
                &format!("Invalid native message: {error}"),
            ),
        };
        let encoded = serde_json::to_vec(&response)?;
        framing::write_message(writer, &encoded, MAX_NATIVE_MESSAGE_BYTES)?;
    }
    Ok(())
}

pub struct NativeHostService {
    paths: HostPaths,
    config: HostConfig,
    policy_store: PolicyStore,
}

impl NativeHostService {
    pub fn load(paths: HostPaths) -> Result<Self, HostError> {
        let config = match HostConfig::load(&paths) {
            Ok(cfg) => cfg,
            Err(_) => {
                // If config file is missing or corrupted, auto-initialize clean installation
                let _ = initialize_installation(&paths)?;
                HostConfig::load(&paths)?
            }
        };
        let policy_store = PolicyStore::new(paths.clone());
        Ok(Self {
            paths,
            config,
            policy_store,
        })
    }

    pub fn handle(&mut self, request: NativeRequest) -> NativeResponse {
        let request_id = request.request_id.clone();
        match self.handle_inner(request) {
            Ok(payload) => ok_response(request_id, payload),
            Err(error) => error_response(Some(request_id), error.code(), &error.to_string()),
        }
    }

    fn handle_inner(&mut self, request: NativeRequest) -> Result<Value, HostError> {
        request.validate()?;
        match request.message_type.as_str() {
            "hello" => Ok(json!({
                "paired": false,
                "pairingRequired": true,
                "protocolVersion": PROTOCOL_VERSION,
            })),
            "ping" | "PING" => {
                let paired = self.config.browser_token_hash.is_some();
                if paired {
                    self.authenticate(request.auth.as_deref())?;
                    write_presence(&browser_presence_path(&self.paths), now_ms())?;
                }
                Ok(json!({
                    "type": "PONG",
                    "timestamp": chrono::Utc::now().to_rfc3339(),
                    "desktopConnected": desktop_is_present(&self.paths),
                }))
            }
            "pair" => {
                let pairing_code = request.auth.as_deref().ok_or(HostError::Authentication)?;
                let browser_token = self.config.consume_pairing(pairing_code, now_ms())?;
                self.config.save(&self.paths)?;
                Ok(json!({
                    "paired": true,
                    "installationId": self.config.installation_id,
                    "sessionToken": browser_token,
                }))
            }
            "get_policy" => {
                self.authenticate(request.auth.as_deref())?;
                write_presence(&browser_presence_path(&self.paths), now_ms())?;
                self.get_policy()
            }
            "request_exception" => {
                self.authenticate(request.auth.as_deref())?;
                self.request_exception(request.payload)
            }
            "status" => {
                self.authenticate(request.auth.as_deref())?;
                self.status()
            }
            "unpair" => {
                self.authenticate(request.auth.as_deref())?;
                self.config.browser_token_hash = None;
                self.config.save(&self.paths)?;
                self.policy_store.clear()?;
                Ok(json!({ "paired": false }))
            }
            _ => Err(HostError::InvalidRequest("unsupported message type".into())),
        }
    }

    fn authenticate(&self, supplied: Option<&str>) -> Result<(), HostError> {
        match supplied {
            Some(token) if self.config.verify_browser_token(token) => Ok(()),
            _ => Err(HostError::Authentication),
        }
    }

    fn get_policy(&mut self) -> Result<Value, HostError> {
        let now = now_ms();
        let mut connection_state = "CONNECTED";
        let mut connection_source = "local-cache";
        let mut last_error: Option<String> = None;

        let max_lease_seconds = self.config.max_lease_seconds;
        if self.config.backend.is_some() {
            let mut client = BackendClient::new(&self.paths, &mut self.config);
            match client.fetch_active_policy() {
                Ok(snapshot) => {
                    self.policy_store.apply_snapshot(
                        snapshot,
                        PolicySource::Backend,
                        max_lease_seconds,
                        now,
                    )?;
                    connection_source = "backend";
                    client
                        .send_heartbeat(&self.policy_store.load_valid(now)?)
                        .ok();
                }
                Err(error) => {
                    connection_state = "DEGRADED";
                    last_error = Some(error.to_string());
                }
            }
        }

        let policy = self.policy_store.load_valid(now)?;
        if policy.get("status").and_then(Value::as_str) == Some("INACTIVE") && last_error.is_some()
        {
            connection_state = "DISCONNECTED";
        }
        Ok(json!({
            "policy": policy,
            "connection": {
                "state": connection_state,
                "source": connection_source,
                "lastError": last_error,
                "desktopConnected": desktop_is_present(&self.paths),
            },
            "reviewUrl": self.config.review_url,
        }))
    }

    fn request_exception(&mut self, payload: Value) -> Result<Value, HostError> {
        let session_id = required_scalar(&payload, "sessionId")?;
        let destination = required_string(&payload, "destination", 8192)?;
        validate_http_destination(&destination)?;
        let duration = payload
            .get("durationMinutes")
            .and_then(Value::as_u64)
            .unwrap_or(5);
        if duration != 5 {
            return Err(HostError::InvalidRequest(
                "only a five-minute exception is supported".into(),
            ));
        }
        let expected_version = payload.get("expectedPolicyVersion").and_then(Value::as_u64);
        let now = now_ms();
        let existing = self.policy_store.load_valid(now)?;
        if existing.get("allowTemporaryExceptions") == Some(&Value::Bool(false)) {
            return Err(HostError::Policy(
                "Temporary access must be configured in SHINPO for this session".into(),
            ));
        }
        if scalar(&existing, "sessionId").as_deref() != Some(session_id.as_str()) {
            return Err(HostError::Policy(
                "Focus session changed before exception approval".into(),
            ));
        }
        if let Some(expected) = expected_version {
            let current = existing
                .get("policyVersion")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if expected != current {
                return Err(HostError::Policy(
                    "policy revision changed; refresh before retrying".into(),
                ));
            }
        }

        let snapshot = if self.config.backend.is_some() {
            let mut client = BackendClient::new(&self.paths, &mut self.config);
            client.request_exception(&session_id, &destination, duration)?
        } else {
            policy::add_local_exception(existing, &destination, duration, now)?
        };
        let stored = self.policy_store.apply_snapshot(
            snapshot,
            if self.config.backend.is_some() {
                PolicySource::Backend
            } else {
                PolicySource::LocalException
            },
            self.config.max_lease_seconds,
            now,
        )?;
        Ok(json!({ "policy": stored }))
    }

    fn status(&mut self) -> Result<Value, HostError> {
        let policy = self.policy_store.load_valid(now_ms())?;
        Ok(json!({
            "paired": true,
            "backendConfigured": self.config.backend.is_some(),
            "policyVersion": policy.get("policyVersion").cloned().unwrap_or(Value::from(0)),
            "sessionId": policy.get("sessionId").cloned().unwrap_or(Value::Null),
            "status": policy.get("status").cloned().unwrap_or(Value::from("INACTIVE")),
        }))
    }
}

fn required_string(value: &Value, key: &str, max_length: usize) -> Result<String, HostError> {
    let string = value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::InvalidRequest(format!("{key} is required")))?;
    if string.is_empty() || string.len() > max_length {
        return Err(HostError::InvalidRequest(format!(
            "{key} has an invalid length"
        )));
    }
    Ok(string.to_owned())
}

fn required_scalar(value: &Value, key: &str) -> Result<String, HostError> {
    scalar(value, key).ok_or_else(|| HostError::InvalidRequest(format!("{key} is required")))
}

fn scalar(value: &Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(Value::String(value)) if !value.is_empty() && value.len() <= 128 => {
            Some(value.clone())
        }
        Some(Value::Number(value)) => Some(value.to_string()),
        _ => None,
    }
}

fn validate_http_destination(destination: &str) -> Result<(), HostError> {
    let parsed = url::Url::parse(destination)
        .map_err(|_| HostError::InvalidRequest("destination is not a valid URL".into()))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(HostError::InvalidRequest(
            "destination must be an HTTP(S) URL without credentials".into(),
        ));
    }
    Ok(())
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn read_json_from<R: Read>(reader: &mut R) -> Result<Value, HostError> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_NATIVE_MESSAGE_BYTES as u64)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() {
        return Err(HostError::InvalidRequest("JSON input is empty".into()));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn read_credentials_from<R: Read>(reader: &mut R) -> Result<CredentialUpdate, HostError> {
    let value = read_json_from(reader)?;
    Ok(serde_json::from_value(value)?)
}

pub fn read_json_file(path: &Path) -> Result<Value, HostError> {
    let metadata = fs::metadata(path)?;
    if metadata.len() > MAX_NATIVE_MESSAGE_BYTES as u64 {
        return Err(HostError::InvalidRequest("policy file is too large".into()));
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub fn write_status_json<W: Write, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> Result<(), HostError> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")?;
    Ok(())
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use tempfile::tempdir;

    fn request(message_type: &str, auth: Option<String>) -> NativeRequest {
        NativeRequest {
            protocol_version: PROTOCOL_VERSION,
            request_id: "qa-1".into(),
            message_type: message_type.into(),
            payload: json!({}),
            auth,
        }
    }

    #[test]
    fn native_pairing_issues_a_separate_token_and_unpair_revokes_it() {
        let dir = tempdir().unwrap();
        let paths = HostPaths {
            config: dir.path().join("config.json"),
            policy: dir.path().join("policy.json"),
            state_dir: dir.path().to_path_buf(),
        };
        let setup = initialize_installation(&paths).unwrap();
        let challenge = setup.pairing_code.unwrap();
        let mut host = NativeHostService::load(paths.clone()).unwrap();
        let response = host.handle(request("pair", Some(challenge.clone())));
        assert!(response.ok);
        let token = response.payload.unwrap()["sessionToken"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(challenge, token);
        assert!(
            NativeHostService::load(paths.clone())
                .unwrap()
                .handle(request("status", Some(token.clone())))
                .ok
        );
        assert!(
            !NativeHostService::load(paths.clone())
                .unwrap()
                .handle(request("status", Some(challenge.clone())))
                .ok
        );

        publish_policy(&paths, json!({"status":"ACTIVE","sessionId":42,"currentPhase":"FOCUS","mode":"PROTECTED","issuedAt":now_ms(),"policyVersion":1,"allowTemporaryExceptions":false,"resources":[]})).unwrap();
        let mut host = NativeHostService::load(paths.clone()).unwrap();
        assert!(host
            .request_exception(
                json!({"sessionId":42,"destination":"https://example.com","durationMinutes":5})
            )
            .unwrap_err()
            .to_string()
            .contains("configured in SHINPO"));

        let mut host = NativeHostService::load(paths.clone()).unwrap();
        assert!(host.handle(request("unpair", Some(token.clone()))).ok);
        assert!(
            !NativeHostService::load(paths)
                .unwrap()
                .handle(request("status", Some(token)))
                .ok
        );
    }

    #[test]
    fn ping_and_uppercase_ping_returns_pong_with_timestamp() {
        let dir = tempdir().unwrap();
        let paths = HostPaths {
            config: dir.path().join("config.json"),
            policy: dir.path().join("policy.json"),
            state_dir: dir.path().to_path_buf(),
        };
        let _ = initialize_installation(&paths).unwrap();
        let mut host = NativeHostService::load(paths).unwrap();

        let ping_res = host.handle(request("ping", None));
        assert!(ping_res.ok);
        let payload = ping_res.payload.unwrap();
        assert_eq!(payload["type"], "PONG");
        assert!(payload["timestamp"].as_str().is_some());

        let ping_upper_res = host.handle(request("PING", None));
        assert!(ping_upper_res.ok);
        let payload_upper = ping_upper_res.payload.unwrap();
        assert_eq!(payload_upper["type"], "PONG");
        assert!(payload_upper["timestamp"].as_str().is_some());
    }

    #[test]
    fn authenticated_ping_reports_desktop_presence_and_refreshes_browser_presence() {
        let dir = tempdir().unwrap();
        let paths = HostPaths {
            config: dir.path().join("config.json"),
            policy: dir.path().join("policy.json"),
            state_dir: dir.path().to_path_buf(),
        };
        let setup = initialize_installation(&paths).unwrap();
        record_desktop_presence(&paths).unwrap();
        let mut host = NativeHostService::load(paths.clone()).unwrap();
        let paired = host.handle(request("pair", setup.pairing_code));
        assert!(paired.ok);
        let token = paired.payload.unwrap()["sessionToken"]
            .as_str()
            .unwrap()
            .to_string();

        let response = NativeHostService::load(paths.clone())
            .unwrap()
            .handle(request("PING", Some(token.clone())));
        assert!(response.ok);
        assert_eq!(response.payload.unwrap()["desktopConnected"], true);
        assert!(browser_is_present(&paths));

        fs::remove_file(desktop_presence_path(&paths)).unwrap();
        let response = NativeHostService::load(paths.clone())
            .unwrap()
            .handle(request("PING", Some(token)));
        assert!(response.ok);
        assert_eq!(response.payload.unwrap()["desktopConnected"], false);
    }
}
