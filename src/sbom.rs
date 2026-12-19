use crate::plan::Evidence;
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub struct Component {
    pub name: String,
    pub version: Option<String>,
    pub purl: String,
    pub note: &'static str,
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"._-~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Debian packages with their installed versions, and pip packages that the
/// evidence only knows by import location (no version, name is the import name).
pub fn components(e: &Evidence) -> Vec<Component> {
    let mut out: Vec<Component> = e
        .debian_packages()
        .into_iter()
        .map(|(name, version)| Component {
            purl: format!("pkg:deb/debian/{}@{}", encode(&name), encode(&version)),
            name,
            version: Some(version),
            note: "Debian package that owns a file the traced run used",
        })
        .collect();
    let mut pip: Vec<String> = e
        .review
        .keys()
        .filter_map(|path| {
            let base = Path::new(path).file_name()?.to_str()?;
            let name = base.strip_suffix(".py").unwrap_or(base);
            (!name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)))
            .then(|| name.to_ascii_lowercase().replace('_', "-"))
        })
        .collect();
    pip.sort();
    pip.dedup();
    out.extend(pip.into_iter().map(|name| Component {
        purl: format!("pkg:pypi/{name}"),
        name,
        version: None,
        note: "pip package seen by import path; the name is the import name and the version is unknown",
    }));
    out
}

pub fn cyclonedx(e: &Evidence) -> Value {
    let comps: Vec<Value> = components(e)
        .into_iter()
        .map(|c| {
            let mut v = json!({
                "type": "library",
                "bom-ref": c.purl,
                "name": c.name,
                "purl": c.purl,
                "properties": [{"name": "woym:evidence", "value": c.note}],
            });
            if let Some(version) = c.version {
                v["version"] = version.into();
            }
            v
        })
        .collect();
    json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "tools": {"components": [{"type": "application", "name": "woym"}]},
            "component": {"type": "application", "name": e.script, "bom-ref": "woym-root"},
        },
        "components": comps,
        "dependencies": [{
            "ref": "woym-root",
            "dependsOn": components(e).into_iter().map(|c| c.purl).collect::<Vec<_>>(),
        }],
    })
}

fn utc(secs: u64) -> String {
    let (days, rem) = (secs / 86400, secs % 86400);
    let z = days as i64 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

pub fn spdx(e: &Evidence, now: u64) -> Value {
    let created = utc(now);
    let comps = components(e);
    let mut packages = vec![json!({
        "SPDXID": "SPDXRef-Root",
        "name": e.script,
        "downloadLocation": "NOASSERTION",
        "filesAnalyzed": false,
    })];
    let mut rels = vec![json!({
        "spdxElementId": "SPDXRef-DOCUMENT",
        "relationshipType": "DESCRIBES",
        "relatedSpdxElement": "SPDXRef-Root",
    })];
    for (i, c) in comps.into_iter().enumerate() {
        let id = format!("SPDXRef-Package-{}", i + 1);
        let mut p = json!({
            "SPDXID": id,
            "name": c.name,
            "downloadLocation": "NOASSERTION",
            "filesAnalyzed": false,
            "comment": c.note,
            "externalRefs": [{
                "referenceCategory": "PACKAGE-MANAGER",
                "referenceType": "purl",
                "referenceLocator": c.purl,
            }],
        });
        if let Some(v) = c.version {
            p["versionInfo"] = v.into();
        }
        packages.push(p);
        rels.push(json!({
            "spdxElementId": "SPDXRef-Root",
            "relationshipType": "DEPENDS_ON",
            "relatedSpdxElement": id,
        }));
    }
    json!({
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": format!("woym-{}", e.script),
        "documentNamespace": format!("https://spdx.invalid/woym/{}-{}", e.script, now),
        "creationInfo": {"created": created, "creators": ["Tool: woym"]},
        "packages": packages,
        "relationships": rels,
    })
}

pub fn run(args: &[String]) -> Result<()> {
    let usage = "usage: woym sbom evidence.json --format cyclonedx|spdx";
    let (mut file, mut format) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--format" => format = it.next(),
            _ if file.is_none() => file = Some(a),
            _ => bail!("{usage}"),
        }
    }
    let (Some(file), Some(format)) = (file, format) else {
        bail!("{usage}");
    };
    let e = Evidence::load(Path::new(file))?;
    let doc = match format.as_str() {
        "cyclonedx" => cyclonedx(&e),
        "spdx" => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
            spdx(&e, now)
        }
        _ => bail!("{usage}"),
    };
    ensure!(doc.is_object(), "internal error");
    println!("{}", serde_json::to_string_pretty(&doc)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::evidence;

    #[test]
    fn debian_purls_use_installed_version() {
        let e = evidence(
            &[("figlet", "2.2.5-3+b2"), ("python3-yaml", "6.0-1:2~x")],
            &[],
            &[],
        );
        let purls: Vec<_> = components(&e).into_iter().map(|c| c.purl).collect();
        assert_eq!(
            purls,
            [
                "pkg:deb/debian/figlet@2.2.5-3%2Bb2",
                "pkg:deb/debian/python3-yaml@6.0-1%3A2~x"
            ]
        );
    }

    #[test]
    fn cyclonedx_shape() {
        let e = evidence(
            &[("jq", "1.7.1-6")],
            &[],
            &["/usr/local/lib/python3.13/dist-packages/x-1.0.dist-info"],
        );
        let v = cyclonedx(&e);
        assert_eq!(v["bomFormat"], "CycloneDX");
        assert_eq!(v["specVersion"], "1.5");
        let c = v["components"].as_array().unwrap();
        assert_eq!(c.len(), 1, "dist-info entry is not guessed: {c:?}");
        assert_eq!(c[0]["purl"], "pkg:deb/debian/jq@1.7.1-6");
        assert_eq!(c[0]["version"], "1.7.1-6");
    }

    #[test]
    fn pip_packages_have_no_version() {
        let e = evidence(&[], &[], &["/opt/v/lib/python3.13/site-packages/My_Pkg"]);
        let v = cyclonedx(&e);
        let c = &v["components"][0];
        assert_eq!(c["purl"], "pkg:pypi/my-pkg");
        assert!(c.get("version").is_none());
    }

    #[test]
    fn spdx_shape() {
        let e = evidence(&[("jq", "1.7.1-6")], &[], &[]);
        let v = spdx(&e, 0);
        assert_eq!(v["spdxVersion"], "SPDX-2.3");
        assert_eq!(v["creationInfo"]["created"], "1970-01-01T00:00:00Z");
        let p = &v["packages"][1];
        assert_eq!(p["versionInfo"], "1.7.1-6");
        assert_eq!(
            p["externalRefs"][0]["referenceLocator"],
            "pkg:deb/debian/jq@1.7.1-6"
        );
        assert_eq!(v["relationships"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn utc_formats_dates() {
        assert_eq!(utc(1_766_145_600), "2025-12-19T12:00:00Z");
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(run(&["x.json".into()]).is_err());
        assert!(run(&["x.json".into(), "--format".into(), "csv".into()]).is_err());
    }
}
