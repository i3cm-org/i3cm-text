//! How the module reads a view of an object the running order deleted (`live`).

use serde_json::json;

use crate::{error_id, live};

#[test]
fn a_view_marked_deleted_reads_as_not_found() {
    let e = live(json!({ "id": "d1", "deleted": true, "types": [] })).unwrap_err();
    assert_eq!(error_id(&e).as_deref(), Some("object.not_found"));
    assert!(e.contains("d1"));
}

#[test]
fn other_views_pass_unchanged() {
    for v in [
        json!({ "id": "d1", "types": [] }),
        json!({ "id": "d1", "deleted": false }),
        json!({ "id": "d1", "deleted": "true" }),
    ] {
        assert_eq!(live(v.clone()).unwrap(), v);
    }
}
