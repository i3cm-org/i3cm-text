//! `guardJobDelete`: the `before` hook on deleting a `tpl:Job`. A job goes only when it is
//! `done` or `failed`; who may delete it is decided by the room it lies in.

use serde_json::{Value, json};

use crate::view::attr;
use crate::{Host, JOB, error, required};

pub fn guard_job_delete(caller: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the job's id",
    )?;
    // only "cannot be read" becomes tpl.not_found; any other error of the kernel passes unchanged
    let view = caller
        .get(id)
        .map_err(|e| match crate::error_id(&e).as_deref() {
            Some("object.not_found" | "rights.denied") => error(
                "tpl.not_found",
                "no such job",
                json!({ "id": id, "hint": "give the id of a job you may read" }),
            ),
            _ => e,
        })?;
    let state = attr(&view, JOB, "state").unwrap_or("");
    if matches!(state, "done" | "failed") {
        return Ok(json!({}));
    }
    Err(error(
        "tpl.job_open",
        "the job is still open and cannot be deleted",
        json!({ "id": id, "state": state, "hint": "wait until the job is done or failed; a job no drone finishes ends with tpl:fail" }),
    ))
}
