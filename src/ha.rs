//! Home-Assistant-REST-Zugriff.
//!
//! HTTP-Fetch (async) plus reine Parser-Funktion, damit das Parsing
//! ohne Server getestet werden kann.

use reqwest::Url;
use serde_json::Value;

/// Der angezeigbare Zustand einer Entity.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityState {
    pub state: String,
    pub unit: Option<String>,
    pub friendly_name: Option<String>,
}

/// Fehler beim Fetch einer Entity.
///
/// `Global` betrifft die gesamte Instanz (URL, Verbindung, Auth,
/// Serverfehler) und wird im Popup nur EINMAL angezeigt, weil er für alle
/// Entities identisch ist. `Entity` betrifft nur eine einzelne Entity
/// (z. B. 404 oder ungültige Antwort) und bleibt pro Entity sichtbar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    Global(String),
    Entity(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Global(msg) | Self::Entity(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for FetchError {}

const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Parst die Antwort von `GET /api/states/<entity_id>`.
pub fn parse_state_response(body: &[u8]) -> Result<EntityState, String> {
    let v: Value = serde_json::from_slice(body).map_err(|e| format!("ungültiges JSON: {e}"))?;
    let state = v
        .get("state")
        .and_then(|s| s.as_str())
        .ok_or_else(|| "Feld \"state\" fehlt".to_string())?
        .to_string();
    let attrs = v.get("attributes");
    Ok(EntityState {
        state,
        unit: attrs
            .and_then(|a| a.get("unit_of_measurement"))
            .and_then(|u| u.as_str())
            .map(str::to_string),
        friendly_name: attrs
            .and_then(|a| a.get("friendly_name"))
            .and_then(|f| f.as_str())
            .map(str::to_string),
    })
}

/// Holt eine Entity per `GET {base_url}/api/states/{entity_id}`.
pub async fn fetch_entity(
    client: &reqwest::Client,
    base_url: &str,
    token: &str,
    entity_id: &str,
) -> Result<EntityState, FetchError> {
    let mut url = Url::parse(base_url)
        .map_err(|error| FetchError::Global(format!("Ungültige Instanz-URL: {error}")))?;
    url.path_segments_mut()
        .map_err(|_| FetchError::Global("Instanz-URL kann keine Pfad-Basis sein".to_string()))?
        .extend(["api", "states", entity_id]);
    let resp = client
        .get(url)
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|e| {
            FetchError::Global(format!("Verbindung fehlgeschlagen: {}", e.without_url()))
        })?;

    let status = resp.status();
    let body = resp.bytes().await.map_err(|e| {
        FetchError::Global(format!("Verbindung fehlgeschlagen: {}", e.without_url()))
    })?;
    if !status.is_success() {
        let code = status.as_u16();
        return Err(match code {
            401 | 403 => {
                FetchError::Global(format!("Authentifizierung fehlgeschlagen (Status {code})"))
            }
            500..=599 => FetchError::Global(format!("Serverfehler (Status {code})")),
            _ => FetchError::Entity(format!("Status {code}")),
        });
    }
    parse_state_response(&body).map_err(FetchError::Entity)
}
