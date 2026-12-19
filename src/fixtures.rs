use crate::plan::Evidence;
use serde_json::{Value, json};

/// Evidence with the given Debian packages (name, version), observed files and
/// pip review paths. Built through JSON, which is how evidence.json is read.
pub fn evidence(pkgs: &[(&str, &str)], files: &[&str], pip: &[&str]) -> Evidence {
    let providers: Vec<Value> = pkgs
        .iter()
        .map(|(p, v)| {
            json!({"requested": format!("/usr/bin/{p}"), "resolved": format!("/usr/bin/{p}"),
                   "package": p, "version": v})
        })
        .collect();
    let review: serde_json::Map<String, Value> =
        pip.iter().map(|p| ((*p).into(), json!("other"))).collect();
    serde_json::from_value(json!({
        "schema": 1, "backend": "aya", "debian": 13, "script": "report.py",
        "providers": providers, "observed": files, "approved": ["report.py"],
        "failed_lookups": 0, "outside_project": 0, "review": review,
    }))
    .unwrap()
}
