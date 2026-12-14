use serde_json::{Value, json};

use super::{Response, route};

#[test]
fn index_and_assets_are_served() {
    let index = route("GET", "/", &[], "initial");
    assert_eq!(index.status, 200);
    assert_eq!(index.content_type, "text/html; charset=utf-8");
    let html = String::from_utf8(index.body).expect("utf8");
    assert!(html.contains("vela playground"));
    assert!(html.contains("/app.js"));
    assert!(html.contains("highlight-layer"));
    assert!(html.contains("data-stage=\"graph\""));

    let script = route("GET", "/app.js", &[], "initial");
    assert_eq!(script.status, 200);
    assert!(
        String::from_utf8(script.body)
            .expect("utf8")
            .contains("analyze")
    );

    let style = route("GET", "/style.css", &[], "initial");
    assert_eq!(style.status, 200);
}

#[test]
fn samples_endpoint_includes_initial_source() {
    let response = route("GET", "/api/samples", &[], "custom-source");
    assert_eq!(response.status, 200);
    let value: Value = serde_json::from_slice(&response.body).expect("json");
    assert_eq!(value["initial"], "custom-source");
    let samples = value["samples"].as_array().expect("samples");
    assert_eq!(samples.len(), 5);
    assert_eq!(samples[0]["name"], "Basics");
}

#[test]
fn analyze_endpoint_returns_ast_and_diagnostics() {
    let body = json!({ "source": "x := 1 + 2 * 3\n" }).to_string();
    let response = route("POST", "/api/analyze", body.as_bytes(), "initial");
    assert_eq!(response.status, 200);
    let value: Value = serde_json::from_slice(&response.body).expect("json");
    assert_eq!(value["ast"]["kind"], "SourceUnit");
    assert_eq!(value["shrub"]["kind"], "Shrubbery");
    assert_eq!(value["stats"]["errors"], 0);
    assert!(
        value["highlights"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        value["astDot"]
            .as_str()
            .is_some_and(|dot| dot.starts_with("digraph"))
    );
}

#[test]
fn analyze_rejects_bad_payloads() {
    let invalid = route("POST", "/api/analyze", b"{not json", "initial");
    assert_eq!(invalid.status, 400);
    let missing = route("POST", "/api/analyze", b"{}", "initial");
    assert_eq!(missing.status, 400);
}

#[test]
fn unknown_routes_return_404_and_health_returns_ok() {
    let missing = route("GET", "/nope", &[], "initial");
    assert_eq!(missing.status, 404);
    let health = route("GET", "/health", &[], "initial");
    assert_eq!(health.status, 200);
    assert_eq!(String::from_utf8(health.body).expect("utf8"), "ok");
}

#[test]
fn query_strings_are_ignored_for_static_routes() {
    let response = route("GET", "/?sample=1", &[], "initial");
    assert_eq!(response.status, 200);
    assert_eq!(response.content_type, "text/html; charset=utf-8");
}

#[test]
fn response_text_sets_plain_content_type() {
    let response = Response::text(404, "missing");
    assert_eq!(response.status, 404);
    assert_eq!(response.content_type, "text/plain; charset=utf-8");
    assert_eq!(response.body, b"missing");
}
