//! The `before` hooks of the module, both refusing always:
//!
//! * `guardFreeze`, on freezing an object that carries `tpl:Rendering`. A frozen document takes no
//!   content any more, so one still waiting for its rendering, or failed, could never be finished
//!   nor ended. The hook refuses the freeze while the part type is attached; once the document is
//!   made (`tpl:Generated`) or discarded, nothing holds it.
//! * `guardMarker`, on creating or attaching `tpl:Attempt` or `tpl:Resolve`. The two types exist
//!   so that `may(id, "create@…")` can ask for a right on a document; attached, they would answer
//!   `false` for everyone. A hook does not change what `may` answers, so the checks stay as they
//!   are while no object ever carries a marker.

use serde_json::{Value, json};

use crate::{error, required};

pub fn guard_freeze(params: &Value) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    // the kernel runs the hook only for an object that carries tpl:Rendering
    Err(error(
        "tpl.rendering_pending",
        "the document is still waiting for its rendering, or failed, and cannot be frozen",
        json!({ "id": id, "hint": "freeze it once it is made; tpl:state tells how far it is; tpl:discard deletes one that is not wanted, or, for one someone put a file into, takes off the module's parts so that it can be frozen" }),
    ))
}

pub fn guard_marker(params: &Value) -> Result<Value, String> {
    let ty = params.get("type").and_then(Value::as_str).unwrap_or("");
    Err(error(
        "tpl.marker_type",
        "this type only marks a right and is never attached",
        json!({ "type": ty, "hint": "grant create on the type in a profile; do not attach it" }),
    ))
}
