//! The failure the kernel attaches is read in one place (`parts`).

use serde_json::json;

use crate::parts::{error_id_of, failure};
use crate::{RENDERING_FAILURE, RUN_PENDING_FAILURE};

#[test]
fn the_error_id_stands_at_the_front_of_the_message() {
    assert_eq!(
        error_id_of("template.compile_failed: main.typ:3:1: unknown variable"),
        "template.compile_failed"
    );
    // what the module rejected with stands behind `tpl.rejected`
    assert_eq!(
        error_id_of("tpl.rejected: tpl.data_too_large: the data are too large"),
        "tpl.data_too_large"
    );
    assert_eq!(error_id_of("tpl.rejected: plain words"), "tpl.rejected");
    // no id in front
    assert_eq!(error_id_of("the worker crashed"), "tpl.render_failed");
    assert_eq!(error_id_of("Not An Id: x"), "tpl.render_failed");
}

#[test]
fn the_failure_is_read_from_the_failure_type() {
    let view = json!({ "id": "J", "parts": [
        { "type": "tpl:Rendering", "attributes": { "worker": "templates" } },
        { "type": "tpl:RenderingFailure", "attributes": { "message": "worker.budget: too slow",
            "attempts": 3, "failedAt": "2026-12-07T10:00:00Z", "processingType": "tpl:Rendering" } } ] });
    let f = failure(&view, RENDERING_FAILURE).expect("a failure");
    assert_eq!(f.error_id, "worker.budget");
    assert_eq!(f.attempts, 3);
    assert_eq!(f.failed_at.as_deref(), Some("2026-12-07T10:00:00Z"));
    assert!(failure(&view, RUN_PENDING_FAILURE).is_none());
    assert!(failure(&json!({ "id": "D", "parts": [] }), RENDERING_FAILURE).is_none());
}
