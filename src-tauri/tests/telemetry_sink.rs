use numerixweave_studio_lib::telemetry::append_json_line;
use serde_json::json;

#[test]
fn appends_one_json_object_per_line_without_truncating_prior_events() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("nested").join("gui.jsonl");

    append_json_line(&path, &json!({"seq": 1, "kind": "click"})).expect("first event");
    append_json_line(&path, &json!({"seq": 2, "kind": "state"})).expect("second event");

    let lines: Vec<serde_json::Value> = std::fs::read_to_string(path)
        .expect("telemetry file")
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid JSON line"))
        .collect();
    assert_eq!(
        lines,
        vec![
            json!({"seq": 1, "kind": "click"}),
            json!({"seq": 2, "kind": "state"}),
        ]
    );
}

#[test]
fn rejects_an_event_larger_than_the_sink_limit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("gui.jsonl");
    let oversized = json!({"payload": "x".repeat(300 * 1024)});

    let error = append_json_line(&path, &oversized).expect_err("oversized event must fail");

    assert!(error.contains("maximum"));
    assert!(!path.exists());
}
