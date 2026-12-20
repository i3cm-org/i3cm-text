//! `guardFreeze`: the `before` hook on freezing an object that carries `tpl:Rendering`. A frozen
//! document takes no content any more, so one still waiting for its rendering, or failed, could
//! never be finished nor ended. The hook refuses the freeze while the part type is attached; once
//! the document is made (`tpl:Generated`) or discarded, nothing holds it.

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
        "tpl.rendering_open",
        "the document is still waiting for its rendering and cannot be frozen",
        json!({ "id": id, "hint": "freeze it once it is made; tpl:state tells how far it is, tpl:discard ends one that is not wanted" }),
    ))
}
