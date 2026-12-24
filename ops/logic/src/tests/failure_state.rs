//! The failure state of a rendering is read and written in one place (`parts`).

use serde_json::json;

use super::fake::rendering;
use crate::parts::{Failure, failure};

#[test]
fn the_failure_state_is_read_in_one_place() {
    // waiting, never failed
    assert_eq!(failure(&rendering("open", 0)), None);
    // waiting after one failed attempt
    let mut once = rendering("open", 1);
    once["parts"][1]["attributes"]["errorId"] = json!("worker.budget");
    assert_eq!(
        failure(&once),
        Some(Failure {
            attempts: 1,
            error_id: Some("worker.budget".into()),
            final_: false,
        })
    );
    // failed for good
    let mut failed = rendering("failed", 3);
    failed["parts"][1]["attributes"]["errorId"] = json!("template.compile_failed");
    let f = failure(&failed).expect("a failure");
    assert!(f.final_);
    assert_eq!(f.attempts, 3);
    // a document without the part has no failure state
    assert_eq!(failure(&json!({ "id": "D", "parts": [] })), None);
}

/// Every source file of the library, as the test knows them; a new file must be added here, so
/// that the check below covers it.
const SOURCES: [(&str, &str); 10] = [
    ("lib.rs", include_str!("../lib.rs")),
    ("request.rs", include_str!("../request.rs")),
    ("drone.rs", include_str!("../drone.rs")),
    ("manage.rs", include_str!("../manage.rs")),
    ("upgrade.rs", include_str!("../upgrade.rs")),
    ("rooms.rs", include_str!("../rooms.rs")),
    ("hooks.rs", include_str!("../hooks.rs")),
    ("view.rs", include_str!("../view.rs")),
    ("data.rs", include_str!("../data.rs")),
    ("tests.rs", include_str!("../tests.rs")),
];

#[test]
fn no_code_outside_parts_touches_the_failure_attributes() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .expect("the source directory")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".rs"))
        .collect();
    on_disk.sort();
    let mut known: Vec<String> = SOURCES.iter().map(|(n, _)| n.to_string()).collect();
    known.push("parts.rs".into());
    known.sort();
    assert_eq!(
        on_disk, known,
        "every source file is listed in this test (parts.rs is the one place allowed)"
    );
    let banned = [
        ["RENDERING, ", "\"state\""].concat(),
        ["RENDERING, ", "\"attempts\""].concat(),
        ["RENDERING, ", "\"errorId\""].concat(),
        ["rendering", "Error"].concat(),
    ];
    for (name, text) in SOURCES {
        for b in &banned {
            assert!(!text.contains(b.as_str()), "{name} names {b}");
        }
    }
}
