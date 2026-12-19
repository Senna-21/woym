use crate::plan::{Evidence, checked, relative};
use std::{fs, os::unix::fs::symlink};

#[test]
fn review_non_debian_python_package_locations() {
    use crate::plan::review_location;
    use std::path::Path;
    for (path, expected) in [
        (
            "/home/name/.local/lib/python3.13/site-packages/x.py",
            Some("user"),
        ),
        (
            "/usr/local/lib/python3.13/dist-packages/x.py",
            Some("local"),
        ),
        (
            "/usr/local/lib/python3.13/site-packages/x.py",
            Some("local"),
        ),
        (
            "/opt/venv/lib/python3.13/site-packages/x/data",
            Some("other"),
        ),
        ("/opt/lib/dist-packages/x.py", Some("other")),
        ("/usr/lib/python3/dist-packages/x.py", None),
        ("/home/name/project/x.py", None),
        ("/opt/site-packages-old/x.py", None),
        ("/opt/my-dist-packages/x.py", None),
        ("lib/site-packages/x.py", None),
        ("/usr/local/lib/python3.13/dist-packages", None),
        ("/home/name/.local/lib/python3.13/site-packages", None),
    ] {
        assert_eq!(review_location(Path::new(path)), expected, "{path}");
    }
}

#[test]
fn review_item_truncates_to_package_entry() {
    use crate::plan::review_item;
    use std::path::{Path, PathBuf};
    assert_eq!(
        review_item(Path::new(
            "/usr/local/lib/python3.13/dist-packages/yaml/__init__.py"
        )),
        Some((
            "local",
            PathBuf::from("/usr/local/lib/python3.13/dist-packages/yaml")
        ))
    );
    assert_eq!(
        review_item(Path::new("/opt/v/lib/python3.13/site-packages/six.py")),
        Some((
            "other",
            PathBuf::from("/opt/v/lib/python3.13/site-packages/six.py")
        ))
    );
}

#[test]
fn resolve_debian_cached_python_sources_only_inside_dist_packages() {
    use crate::plan::module_source;
    use std::path::Path;
    let base = Path::new("/usr/lib/python3/dist-packages");
    for (seen, owned) in [
        ("x/__pycache__/helpers.cpython-313.pyc", "x/helpers.py"),
        (
            "x/__pycache__/helpers.cpython-311.opt-1.pyc",
            "x/helpers.py",
        ),
        (
            "x/native.cpython-313-x86_64-linux-gnu.so",
            "x/native.cpython-313-x86_64-linux-gnu.so",
        ),
        ("x.py", "x.py"),
    ] {
        assert_eq!(module_source(&base.join(seen)), Some(base.join(owned)));
    }
    for other in [
        "../local.py",
        "x/README",
        "x/data.pyc",
        "/usr/local/lib/python3/site-packages/x.py",
        "/usr/lib/python3.13/os.py",
    ] {
        assert_eq!(module_source(&base.join(other)), None);
    }
}

const FIXTURE: &str = r#"{
    "schema":1, "backend":"aya", "debian":13, "script":"count.py",
    "providers":[{"requested":"/usr/bin/wc","resolved":"/usr/bin/wc","package":"coreutils","version":"9.7-3"}],
    "observed":["data/a.txt","count.py","other"],
    "approved":["data/a.txt","count.py","count.py"],
    "failed_lookups":2,"outside_project":4
}"#;

#[test]
fn saved_evidence_renders_without_a_host_lookup() {
    let evidence: Evidence = serde_json::from_str(FIXTURE).unwrap();
    let recipe = evidence.render().unwrap();
    let saved = serde_json::to_vec(&evidence).unwrap();
    let replay: Evidence = serde_json::from_slice(&saved).unwrap();
    assert_eq!(recipe, replay.render().unwrap());
    assert!(recipe.contains("coreutils python3"));
    assert!(!recipe.contains("other"));
    assert_eq!(recipe.matches("COPY ").count(), 2);
    assert!(recipe.ends_with("CMD [\"python3\", \"count.py\"]\n"));
}

#[test]
fn install_each_package_once_even_when_helpers_share_an_owner() {
    let mut saved: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    saved["debian"] = 12.into();
    let providers = saved["providers"].as_array_mut().unwrap();
    let mut helper = providers[0].clone();
    helper["requested"] = "/bin/cat".into();
    helper["resolved"] = "/usr/bin/cat".into();
    providers.push(helper);
    providers.push(serde_json::json!({
        "requested": "/usr/bin/banner",
        "resolved": "/usr/bin/banner-real",
        "package": "ascii-tools++",
        "version": "1.0"
    }));
    let evidence: Evidence = serde_json::from_value(saved).unwrap();
    let recipe = evidence.render().unwrap();
    assert!(recipe.starts_with("FROM debian:12-slim\n"));
    assert!(recipe.contains("--no-install-recommends ascii-tools++ coreutils python3 &&"));
}

#[test]
fn reject_unsupported_evidence_and_unsafe_approvals() {
    let original: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    for (field, value) in [
        ("schema", 2.into()),
        ("debian", 14.into()),
        ("approved", serde_json::json!(["data/a.txt"])),
    ] {
        let mut saved = original.clone();
        saved[field] = value;
        let evidence: Evidence = serde_json::from_value(saved).unwrap();
        assert!(evidence.render().is_err(), "{field}");
    }
    for name in [
        "DoCkErFiLe",
        "dOcKeRfIlE/data",
        "data/.secret",
        "data/../secret",
    ] {
        let mut saved = original.clone();
        for field in ["observed", "approved"] {
            saved[field][0] = name.into();
        }
        let evidence: Evidence = serde_json::from_value(saved).unwrap();
        assert!(evidence.render().is_err(), "{name}");
    }
}

#[test]
fn reject_in_project_file_aliases_and_directories() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join("data")).unwrap();
    fs::write(root.join("data/input"), "private").unwrap();
    symlink("input", root.join("data/alias")).unwrap();
    assert!(checked(&root, "data/input").is_ok());
    assert!(checked(&root, "data/alias").is_err());
    assert!(checked(&root, "data").is_err());
}

#[test]
fn reject_unobserved_files_and_package_injection() {
    for invalid in [
        FIXTURE.replace("coreutils", "pkg && echo bad"),
        FIXTURE.replace("\"approved\":[", "\"approved\":[\"secret\","),
    ] {
        assert!(
            serde_json::from_str::<Evidence>(&invalid)
                .unwrap()
                .render()
                .is_err()
        );
    }
}

#[test]
fn reject_symlink_escape_and_unsafe_names() {
    for name in [
        "/etc/passwd",
        "../escape",
        "a/../b",
        ".env",
        "data//path",
        "-option",
        "bad\nname",
    ] {
        assert!(relative(name).is_err());
    }
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("file"), "outside").unwrap();
    symlink(outside.path(), root.path().join("link")).unwrap();
    assert!(checked(root.path(), "link/file").is_err());
}

#[test]
fn preserve_previous_runs_and_refuse_output_symlinks() {
    use crate::plan::{Observations, finish};
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let capture = || {
        finish(
            root.path().into(),
            "test.py".into(),
            vec![],
            Observations::default(),
        )
    };
    if !std::path::Path::new("/etc/debian_version").exists() {
        return;
    }
    capture().unwrap();
    let first = root.path().join(".woym/run-0001/evidence.json");
    fs::write(&first, b"keep").unwrap();
    capture().unwrap();
    assert_eq!(fs::read(first).unwrap(), b"keep");
    let other = tempfile::tempdir().unwrap();
    symlink(outside.path(), other.path().join(".woym")).unwrap();
    assert!(
        finish(
            other.path().into(),
            "test.py".into(),
            vec![],
            Observations::default()
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}
