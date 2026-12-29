use cosmic_applet_homeassistant::applet::summarize_errors;
use cosmic_applet_homeassistant::ha::{EntityState, FetchError};

fn results(
    entries: Vec<(&str, Result<EntityState, FetchError>)>,
) -> Vec<(String, Result<EntityState, FetchError>)> {
    entries
        .into_iter()
        .map(|(id, r)| (id.to_string(), r))
        .collect()
}

#[test]
fn connection_errors_collapse_to_single_message() {
    let r = results(vec![
        (
            "sensor.a",
            Err(FetchError::Global("Verbindung fehlgeschlagen".into())),
        ),
        (
            "sensor.b",
            Err(FetchError::Global("Verbindung fehlgeschlagen".into())),
        ),
        (
            "sensor.c",
            Err(FetchError::Global("Verbindung fehlgeschlagen".into())),
        ),
    ]);
    assert_eq!(
        summarize_errors(&r),
        vec!["Verbindung fehlgeschlagen".to_string()]
    );
}

#[test]
fn entity_errors_remain_per_entity() {
    let r = results(vec![
        ("sensor.a", Err(FetchError::Entity("Status 404".into()))),
        ("sensor.b", Err(FetchError::Entity("Status 404".into()))),
    ]);
    assert_eq!(
        summarize_errors(&r),
        vec![
            "sensor.a: Status 404".to_string(),
            "sensor.b: Status 404".to_string()
        ]
    );
}

#[test]
fn global_error_wins_over_entity_errors() {
    let r = results(vec![
        ("sensor.a", Err(FetchError::Entity("Status 404".into()))),
        (
            "sensor.b",
            Err(FetchError::Global("Verbindung fehlgeschlagen".into())),
        ),
    ]);
    assert_eq!(
        summarize_errors(&r),
        vec!["Verbindung fehlgeschlagen".to_string()]
    );
}

#[test]
fn successful_results_produce_no_errors() {
    let ok = Ok(EntityState {
        state: "42".into(),
        unit: None,
        friendly_name: None,
    });
    let r = results(vec![("sensor.a", ok)]);
    assert!(summarize_errors(&r).is_empty());
}
