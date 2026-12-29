use crate::config::{AppConfig, EntityConfig};
use crate::fl;
use crate::ha::{self, EntityState, FetchError};
use crate::refresh::RefreshFlow;
use chrono::{DateTime, Local};
use cosmic::app::{Core, Task};
use cosmic::cosmic_theme::Spacing;
use cosmic::iced::platform_specific::shell::wayland::commands::popup::{destroy_popup, get_popup};
use cosmic::iced::{widget::svg, window, Alignment, Length, Rectangle};
use cosmic::widget::{autosize, button, column, container, divider, row, text, Id};
use cosmic::{applet, theme, Element};
use std::collections::HashMap;
use std::sync::LazyLock;

pub const APP_ID: &str = "net.d11n.CosmicHomeassistant";

const LOGO_SVG: &str = include_str!("../assets/ha.svg");

/// Wartet, bis sich die Config-Datei ändert (mtime), und liefert dann die
/// neue mtime. Ein Polling per stat() pro Sekunde ist negligible billig —
/// das erlaubt Auto-Refresh nach Speichern im Settings-Fenster ohne
/// Subscription-Mechanik.
async fn wait_for_config_change(
    baseline: Option<std::time::SystemTime>,
) -> Option<std::time::SystemTime> {
    let path = crate::config::config_path()?;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(t) = mtime {
            if baseline.is_none_or(|b| t != b) {
                return Some(t);
            }
        }
    }
}

/// Letzter bekannter Wert je Entity-ID; `Err(())` = Fetch fehlgeschlagen.
pub type EntityValues = HashMap<String, Result<EntityState, ()>>;

/// Unix-Sekunden als lokale `HH:MM:SS`-Zeit.
#[must_use]
pub fn fmt_updated(unix: i64) -> String {
    DateTime::from_timestamp(unix, 0)
        .map(|d| d.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_else(|| unix.to_string())
}

/// numerische States auf maximal 3 Nachkommastellen runden; nicht-numerische
/// States (z. B. "on") bleiben unverändert. Überzählige Nullen am Ende werden
/// entfernt (23.500 → 23.5, 21.000 → 21).
#[must_use]
pub fn format_state(state: &str) -> String {
    match state.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => {
            let rounded = (v * 1000.0).round() / 1000.0;
            let mut s = format!("{:.3}", rounded);
            s = s.trim_end_matches('0').trim_end_matches('.').to_string();
            if s == "-0" {
                s = "0".to_string();
            }
            s
        }
        _ => state.to_string(),
    }
}

/// Panel-Zeile: Werte aller konfigurierten Entities in Konfig-Reihenfolge.
/// Keine Entities → leerer String (dann nur das Logo).
pub fn format_panel_line(values: &EntityValues, entities: &[EntityConfig]) -> String {
    entities
        .iter()
        .filter_map(|e| {
            values.get(&e.entity_id).map(|r| match r {
                Ok(s) => match &s.unit {
                    Some(unit) => format!("{} {}", format_state(&s.state), unit),
                    None => format_state(&s.state),
                },
                Err(()) => "—".to_string(),
            })
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Holt alle konfigurierten Entities parallel.
/// Mergt Fetch-Ergebnisse in die Wert-Map.
///
/// Regel: `Ok` überschreibt immer (neue Daten). `Err` (Request
/// fehlgeschlagen — Netzwerk, Auth, unbekannte Entity) lässt den zuletzt
/// angezeigten Wert unangetastet; erst wenn eine Entity noch nie erfolgreich
/// geladen wurde, erscheint der „—“-Platzhalter. So führt ein
/// Verbindungsabbruch nicht zu einer leeren Anzeige.
///
/// Rückgabe: `true`, wenn mindestens ein neuer Wert übernommen wurde —
/// nur dann läuft die „Aktualisiert“-Uhr weiter.
pub fn merge_fetched(
    values: &mut EntityValues,
    results: Vec<(String, Result<EntityState, ()>)>,
) -> bool {
    let mut any = false;
    for (id, r) in results {
        if r.is_ok() {
            values.insert(id, r);
            any = true;
        }
        // Err: nichts eintragen — der alte Wert bleibt; eine nie geladene
        // Entity bleibt draußen (Panel lässt sie weg, Popup zeigt „—“).
    }
    any
}

/// Newest fetch outcome for an entity id. `errors` is separate so old values
/// survive a failed refresh, but the error remains visible to the user.
#[derive(Debug, Clone)]
pub struct FetchOutcome {
    pub values: Vec<(String, Result<EntityState, ()>)>,
    pub errors: Vec<String>,
}

async fn fetch_all(cfg: AppConfig) -> FetchOutcome {
    let base_url = cfg.instance_url.clone();
    let token = cfg.access_token.clone();
    let configured = !base_url.is_empty() && !token.is_empty();
    let client = reqwest::Client::new();
    let futures = cfg.entities.iter().map(|e| {
        let id = e.entity_id.clone();
        let base_url = base_url.clone();
        let token = token.clone();
        let client = client.clone();
        async move {
            let r = if !configured {
                Err(FetchError::Global(
                    "Home Assistant URL and access token are not configured".to_string(),
                ))
            } else {
                ha::fetch_entity(&client, &base_url, &token, &id).await
            };
            (id, r)
        }
    });
    let results = futures_util::future::join_all(futures).await;
    FetchOutcome {
        errors: summarize_errors(&results),
        values: results
            .into_iter()
            .map(|(id, r)| (id, r.map_err(|_| ())))
            .collect(),
    }
}

/// Fasst Fetch-Fehler für das Popup zusammen: globale Fehler (Verbindung,
/// URL, Auth, Server) erscheinen genau EINMAL, statt pro Entity wiederholt
/// zu werden. Entity-spezifische Fehler bleiben pro Entity sichtbar.
pub fn summarize_errors(results: &[(String, Result<EntityState, FetchError>)]) -> Vec<String> {
    let mut global: Option<String> = None;
    let mut entity_errors = Vec::new();
    for (id, result) in results {
        if let Err(err) = result {
            match err {
                FetchError::Global(msg) => {
                    if global.is_none() {
                        global = Some(msg.clone());
                    }
                }
                FetchError::Entity(msg) => entity_errors.push(format!("{id}: {msg}")),
            }
        }
    }
    match global {
        Some(msg) => vec![msg],
        None => entity_errors,
    }
}

// TODO: Refresh-Intervall siehe oben (konstant).

static AUTOSIZE_MAIN_ID: LazyLock<Id> = LazyLock::new(|| Id::new("autosize-main"));

/// Resolves `name` as a sibling of `exe_path`.
pub fn sibling_binary(exe_path: &str, name: &str) -> String {
    match std::path::Path::new(exe_path).parent() {
        Some(dir) => dir.join(name).to_string_lossy().into_owned(),
        None => name.to_string(),
    }
}

/// Path of the settings binary next to the running applet binary.
pub fn settings_binary_path() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(sibling_binary(
        &exe.to_string_lossy(),
        "cosmic-applet-homeassistant-settings",
    ))
}

/// Startet das Applet (aufgerufen aus `main`).
pub fn run() -> cosmic::iced::Result {
    cosmic::applet::run::<HomeAssistantApplet>(())
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Button-Bounds (in Fenster-Koordinaten) für die Popup-Positionierung.
    TogglePopup(Rectangle),
    PopupClosed(window::Id),
    Fetched(u64, FetchOutcome),
    Tick(u64),
    /// Config-Datei hat sich geändert (Settings-Fenster hat gespeichert).
    ConfigChanged(Option<std::time::SystemTime>),
    OpenSettings,
    Quit,
}

#[derive(Default)]
pub struct HomeAssistantApplet {
    core: Core,
    popup: Option<window::Id>,
    cfg: AppConfig,
    values: EntityValues,
    /// mtime der Config beim letzten Beobachten (Basis für den Watcher).
    config_mtime: Option<std::time::SystemTime>,
    /// Letzter abgeschlossener Fetch-Cycle (Unix-Sekunden).
    last_updated_unix: Option<i64>,
    flow: RefreshFlow,
    errors: Vec<String>,
}

/// Popup-Zeilen: (Anzeigename, Wert) in Konfig-Reihenfolge.
pub fn popup_rows(values: &EntityValues, entities: &[EntityConfig]) -> Vec<(String, String)> {
    entities
        .iter()
        .map(|e| {
            let value = match values.get(&e.entity_id) {
                Some(Ok(s)) => match &s.unit {
                    Some(unit) => format!("{} {}", format_state(&s.state), unit),
                    None => format_state(&s.state),
                },
                _ => "—".to_string(),
            };
            (e.name.clone(), value)
        })
        .collect()
}

/// Panel-Beschriftung: formatierte Werte der konfigurierten Entities.
fn panel_element(state: &HomeAssistantApplet) -> Element<'_, Message> {
    let line = format_panel_line(&state.values, state.cfg.panel_entities());
    let h = state.core.applet.suggested_size(true).0 as f32;
    if state.core.applet.is_horizontal() {
        let mut r = row![]
            .align_y(Alignment::Center)
            .spacing(state.core.applet.suggested_padding(true).0 / 2);
        r = r.push(
            container(
                svg(svg::Handle::from_memory(LOGO_SVG.as_bytes().to_vec()))
                    .width(Length::Fixed(h))
                    .height(Length::Fixed(h)),
            )
            .align_y(Alignment::Center),
        );
        if !line.is_empty() {
            r = r.push(state.core.applet.text(line));
        }
        r.into()
    } else {
        column![state.core.applet.text(line)]
            .align_x(Alignment::Center)
            .into()
    }
}

fn popup_element(state: &HomeAssistantApplet) -> Element<'_, Message> {
    let Spacing {
        space_xxs,
        space_s,
        space_m,
        ..
    } = cosmic::theme::active().cosmic().spacing;

    let mut col = column![]
        .padding([space_s, 0, space_xxs, 0])
        .spacing(space_xxs);

    // Kopfzeile: Titel links, "Aktualisiert" rechts (Muster OpenCode-Widget).
    let head: Element<'_, Message> = match state.last_updated_unix {
        Some(unix) => row![
            text::heading(fl!("popup-title")).width(Length::Fill),
            text::body(fl!("updated-at", t = fmt_updated(unix))),
        ]
        .align_y(Alignment::Center)
        .padding([0, space_m])
        .into(),
        None => container(text::heading(fl!("popup-title")))
            .padding([0, space_m])
            .into(),
    };
    col = col.push(head);

    col = col.push(container(divider::horizontal::default()).padding([space_xxs, 0]));
    if !state.errors.is_empty() {
        let error_color: cosmic::iced::Color =
            cosmic::theme::active().cosmic().destructive_color().into();
        col = col.push(
            container(
                text::body(fl!("fetch-error", e = state.errors.join("; "))).class(error_color),
            )
            .padding([0, space_m]),
        );
    }

    // Entity-Werte-Zeilen (Label links, Wert + Einheit rechts).
    let rows = popup_rows(&state.values, &state.cfg.entities);
    if rows.is_empty() {
        col = col.push(container(text::body(fl!("no-entities"))).padding([0, space_m]));
    } else {
        for (name, value) in rows {
            col = col.push(
                row![text::body(name).width(Length::Fill), text::body(value),]
                    .padding([0, space_m])
                    .spacing(space_s),
            );
        }
    }

    // Trennlinie direkt über der Beenden-Zeile: kein unteres Padding,
    // damit der Abstand zur Menü-Zeile nicht zu groß wird.
    col = col.push(container(divider::horizontal::default()).padding([space_xxs, 0, 0, 0]));
    col =
        col.push(applet::menu_button(text::body(fl!("settings"))).on_press(Message::OpenSettings));
    col = col.push(applet::menu_button(text::body(fl!("quit"))).on_press(Message::Quit));
    container(col).into()
}

impl cosmic::Application for HomeAssistantApplet {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn init(core: Core, _flags: ()) -> (Self, Task<Message>) {
        let mut app = Self {
            core,
            popup: None,
            cfg: AppConfig::default(),
            values: EntityValues::new(),
            config_mtime: None,
            last_updated_unix: None,
            flow: RefreshFlow::default(),
            errors: Vec::new(),
        };
        app.cfg = crate::config::load();
        let generation = app.flow.start();
        let cfg = app.cfg.clone();
        (
            app,
            Task::batch(vec![
                Task::perform(fetch_all(cfg), move |outcome| {
                    cosmic::Action::App(Message::Fetched(generation, outcome))
                }),
                Task::perform(wait_for_config_change(None), |t| {
                    cosmic::Action::App(Message::ConfigChanged(t))
                }),
            ]),
        )
    }

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::TogglePopup(bounds) => {
                self.cfg = crate::config::load();
                if let Some(p) = self.popup.take() {
                    destroy_popup(p)
                } else {
                    let new_id = window::Id::unique();
                    self.popup = Some(new_id);
                    let mut popup_settings = self.core.applet.get_popup_settings(
                        self.core.main_window_id().unwrap(),
                        new_id,
                        None,
                        None,
                        None,
                    );
                    popup_settings.positioner.size = None;
                    // Anker = gesamtes Widget (nicht nur das Icon-Quadrat),
                    // damit das Popup zentriert darunter erscheint.
                    popup_settings.positioner.anchor_rect = Rectangle {
                        x: bounds.x as i32,
                        y: bounds.y as i32,
                        width: bounds.width.max(1.0) as i32,
                        height: bounds.height.max(1.0) as i32,
                    };
                    get_popup(popup_settings)
                }
            }
            Message::PopupClosed(id) => {
                if self.popup.as_ref() == Some(&id) {
                    self.popup = None;
                }
                Task::none()
            }
            Message::Fetched(generation, outcome) => {
                if !self.flow.accept_finished(generation) {
                    return Task::none();
                }
                self.flow.finished(generation);
                self.errors = outcome.errors;
                if merge_fetched(&mut self.values, outcome.values) {
                    self.last_updated_unix = Some(chrono::Utc::now().timestamp());
                }
                let interval = crate::config::refresh_interval(&self.cfg);
                Task::perform(tokio::time::sleep(interval), move |_| {
                    cosmic::Action::App(Message::Tick(generation))
                })
            }
            Message::Tick(generation) => {
                if !self.flow.tick(generation) {
                    return Task::none();
                }
                let cfg = self.cfg.clone();
                let generation = self.flow.start();
                Task::perform(fetch_all(cfg), move |r| {
                    cosmic::Action::App(Message::Fetched(generation, r))
                })
            }
            Message::ConfigChanged(mtime) => {
                self.config_mtime = mtime;
                self.cfg = crate::config::load();
                let cfg = self.cfg.clone();
                let generation = self.flow.start();
                Task::batch(vec![
                    Task::perform(fetch_all(cfg), move |r| {
                        cosmic::Action::App(Message::Fetched(generation, r))
                    }),
                    Task::perform(wait_for_config_change(mtime), |t| {
                        cosmic::Action::App(Message::ConfigChanged(t))
                    }),
                ])
            }
            Message::OpenSettings => match settings_binary_path() {
                Some(path) => {
                    let child = std::process::Command::new(path).spawn();
                    if let Err(e) = child {
                        tracing::error!("Settings-Fenster starten: {e}");
                    }
                    Task::none()
                }
                None => {
                    tracing::error!("Settings-Binary nicht gefunden");
                    Task::none()
                }
            },
            Message::Quit => {
                std::process::exit(0);
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let padding = self.core.applet.suggested_padding(true).0;
        let btn = button::custom(panel_element(self))
            .padding(if self.core.applet.is_horizontal() {
                [0, padding]
            } else {
                [padding, 0]
            })
            .class(theme::Button::AppletIcon)
            .on_press_with_rectangle(move |offset, bounds| {
                Message::TogglePopup(Rectangle {
                    x: bounds.x - offset.x,
                    y: bounds.y - offset.y,
                    width: bounds.width,
                    height: bounds.height,
                })
            });

        autosize::autosize(btn, AUTOSIZE_MAIN_ID.clone()).into()
    }

    fn view_window(&self, _id: window::Id) -> Element<'_, Message> {
        self.core.applet.popup_container(popup_element(self)).into()
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(applet::style())
    }
}
