//! The one place that reads the catalog for the stateful test host: the module's entry as the
//! catalog file names it (`TPL_CATALOG`), and the profiles of other modules from
//! `fixtures/foreign-profiles.json`. If the kernel's catalog differs in shape, only this file
//! changes.

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Right {
    pub sign: String,
    pub art: Vec<String>,
    pub types: Vec<String>,
    pub room: String,
    pub when: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub includes: Vec<String>,
    pub rights: Vec<Right>,
}

#[derive(Clone, Debug)]
pub struct Operation {
    pub name: String,
    pub impersonates: Vec<String>,
    pub hook_only: bool,
}

#[derive(Clone, Debug)]
pub struct Hook {
    pub type_: Option<String>,
    pub on: String,
    pub phase: String,
    pub op: String,
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub module: String,
    pub version: String,
    pub rooms: Vec<String>,
    pub profiles: Vec<Profile>,
    pub carriers: Vec<(String, Vec<String>)>,
    pub operations: Vec<Operation>,
    pub hooks: Vec<Hook>,
    pub placements: Vec<Value>,
    /// `ns:name` -> (type, where)
    pub filters: Vec<(String, String, String)>,
}

const FOREIGN: &str = include_str!("fixtures/foreign-profiles.json");

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn profile(p: &Value) -> Profile {
    Profile {
        name: s(p, "name"),
        includes: strings(&p["includes"]),
        rights: p["rights"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| Right {
                sign: s(r, "sign"),
                art: strings(&r["art"]),
                types: strings(&r["types"]),
                room: s(r, "room"),
                when: r.get("when").and_then(Value::as_str).map(String::from),
            })
            .collect(),
    }
}

impl Catalog {
    /// Reads the file `TPL_CATALOG` names. There is no default path and no skipping: without the
    /// variable or the file every test that builds a `World` fails.
    pub fn load() -> Catalog {
        let path = std::env::var("TPL_CATALOG").unwrap_or_else(|_| {
            panic!(
                "TPL_CATALOG is not set: point it to the catalog the kernel's typecat writes for this module (see docs/developer/building-and-testing.md)"
            )
        });
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("TPL_CATALOG names {path}, which cannot be read: {e}"));
        let v: Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("TPL_CATALOG names {path}, which is not JSON: {e}"));
        Catalog::from_value(&v)
    }

    pub fn from_value(v: &Value) -> Catalog {
        let m = v["modules"]
            .as_array()
            .and_then(|a| a.iter().find(|m| m["name"] == "tpl"))
            .expect("the catalog holds the module tpl");
        let foreign: Value = serde_json::from_str(FOREIGN).expect("foreign profiles");
        let mut profiles: Vec<Profile> = m["profiles"]
            .as_array()
            .into_iter()
            .flatten()
            .map(profile)
            .collect();
        profiles.extend(
            foreign["profiles"]
                .as_array()
                .into_iter()
                .flatten()
                .map(profile),
        );
        Catalog {
            module: s(m, "name"),
            version: s(m, "version"),
            rooms: strings(&m["rooms"]),
            profiles,
            carriers: m["carriers"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| (s(c, "name"), strings(&c["profiles"])))
                .collect(),
            operations: m["operations"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|o| Operation {
                    name: s(o, "name"),
                    impersonates: strings(&o["impersonates"]),
                    hook_only: o["hookOnly"].as_bool().unwrap_or(false),
                })
                .collect(),
            hooks: m["hooks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|h| Hook {
                    type_: h.get("type").and_then(Value::as_str).map(String::from),
                    on: s(h, "on"),
                    phase: h
                        .get("phase")
                        .and_then(Value::as_str)
                        .unwrap_or("after")
                        .to_string(),
                    op: s(h, "op"),
                })
                .collect(),
            placements: m["placements"].as_array().cloned().unwrap_or_default(),
            // a list of `{name, type, where}` with qualified names
            filters: m["filters"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| (s(f, "name"), s(f, "type"), s(f, "where")))
                .collect(),
        }
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    /// A copy without one row of a profile (for the counter-checks of the carrier's rights).
    pub fn without_row(&self, profile: &str, index: usize) -> Catalog {
        let mut c = self.clone();
        let p = c
            .profiles
            .iter_mut()
            .find(|p| p.name == profile)
            .expect("profile");
        p.rights.remove(index);
        c
    }
}
