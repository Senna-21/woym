use crate::plan::Evidence;
use anyhow::{Result, bail};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};

pub fn apt(e: &Evidence) -> String {
    let mut pkgs = e.debian_packages().into_keys().collect::<Vec<_>>();
    pkgs.push("python3".into());
    pkgs.sort();
    pkgs.dedup();
    pkgs.iter().map(|p| format!("{p}\n")).collect()
}

/// Build from the generated Dockerfile, or with `base` use a plain Debian image and
/// install the packages after creation.
pub fn devcontainer(e: &Evidence, base: bool) -> String {
    let doc = if base {
        let list = apt(e).lines().collect::<Vec<_>>().join(" ");
        json!({
            "name": e.script,
            "image": format!("debian:{}-slim", e.debian),
            "postCreateCommand": format!(
                "sudo apt-get update && sudo apt-get install -y --no-install-recommends {list}"
            ),
        })
    } else {
        json!({
            "name": e.script,
            "build": {"dockerfile": "Dockerfile", "context": "."},
        })
    };
    serde_json::to_string_pretty(&doc).expect("json") + "\n"
}

fn nix_name(pkg: &str) -> Option<String> {
    const SAME: &[&str] = &[
        "python3",
        "figlet",
        "jq",
        "gzip",
        "curl",
        "git",
        "ffmpeg",
        "imagemagick",
        "sqlite3",
        "graphviz",
        "bash",
        "coreutils",
        "gawk",
        "ripgrep",
        "tree",
        "zip",
        "unzip",
        "wget",
    ];
    const RENAMED: &[(&str, &str)] = &[
        ("python3-yaml", "python3Packages.pyyaml"),
        ("python3-requests", "python3Packages.requests"),
        ("python3-numpy", "python3Packages.numpy"),
        ("python3-six", "python3Packages.six"),
        ("python3-jinja2", "python3Packages.jinja2"),
        ("python3-dateutil", "python3Packages.python-dateutil"),
        ("sqlite3", "sqlite"),
        ("imagemagick-7.q16", "imagemagick"),
        ("libxml2-utils", "libxml2"),
        ("bsdextrautils", "util-linux"),
        ("findutils", "findutils"),
        ("sed", "gnused"),
        ("grep", "gnugrep"),
        ("tar", "gnutar"),
        ("bzip2", "bzip2"),
        ("xz-utils", "xz"),
        ("p7zip-full", "p7zip"),
    ];
    if let Some((_, n)) = RENAMED.iter().find(|(d, _)| *d == pkg) {
        return Some((*n).into());
    }
    SAME.contains(&pkg).then(|| pkg.into())
}

pub fn nix(e: &Evidence) -> String {
    let mut mapped = BTreeMap::new();
    let mut unmapped = Vec::new();
    mapped.insert("python3".to_owned(), "python3".to_owned());
    for pkg in e.debian_packages().into_keys() {
        match nix_name(&pkg) {
            Some(n) => {
                mapped.insert(pkg, n);
            }
            None => unmapped.push(pkg),
        }
    }
    let mut out = String::from(
        "{ pkgs ? import <nixpkgs> {} }:\n\npkgs.mkShell {\n  packages = with pkgs; [\n",
    );
    let mut names: Vec<_> = mapped.into_values().collect();
    names.sort();
    names.dedup();
    for n in names {
        out.push_str(&format!("    {n}\n"));
    }
    out.push_str("  ];\n");
    for pkg in unmapped {
        out.push_str(&format!(
            "  # no nixpkgs mapping for Debian package: {pkg}\n"
        ));
    }
    out.push_str("}\n");
    out
}

pub fn run(args: &[String]) -> Result<()> {
    let usage = "usage: woym export evidence.json --format devcontainer|nix|apt [--base]";
    let (mut file, mut format, mut base) = (None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--format" => format = it.next(),
            "--base" => base = true,
            _ if file.is_none() => file = Some(a),
            _ => bail!("{usage}"),
        }
    }
    let (Some(file), Some(format)) = (file, format) else {
        bail!("{usage}");
    };
    let e = Evidence::load(Path::new(file))?;
    let text = match format.as_str() {
        "devcontainer" => devcontainer(&e, base),
        "nix" => nix(&e),
        "apt" => apt(&e),
        _ => bail!("{usage}"),
    };
    print!("{text}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::evidence;

    #[test]
    fn apt_list_is_sorted_and_unique() {
        let e = evidence(&[("jq", "1"), ("figlet", "2"), ("python3", "3")], &[], &[]);
        assert_eq!(apt(&e), "figlet\njq\npython3\n");
    }

    #[test]
    fn devcontainer_builds_from_dockerfile() {
        let v: serde_json::Value =
            serde_json::from_str(&devcontainer(&evidence(&[("jq", "1")], &[], &[]), false))
                .unwrap();
        assert_eq!(v["build"]["dockerfile"], "Dockerfile");
        assert!(v.get("image").is_none());
    }

    #[test]
    fn devcontainer_base_image_installs_with_apt() {
        let v: serde_json::Value =
            serde_json::from_str(&devcontainer(&evidence(&[("jq", "1")], &[], &[]), true)).unwrap();
        assert_eq!(v["image"], "debian:13-slim");
        let cmd = v["postCreateCommand"].as_str().unwrap();
        assert!(cmd.ends_with("jq python3"), "{cmd}");
        assert!(v.get("features").is_none());
    }

    #[test]
    fn nix_maps_and_comments_unmapped() {
        let e = evidence(
            &[("figlet", "1"), ("python3-yaml", "1"), ("libfoo1", "1")],
            &[],
            &[],
        );
        let text = nix(&e);
        assert!(text.contains("    figlet\n"));
        assert!(text.contains("    python3Packages.pyyaml\n"));
        assert!(text.contains("# no nixpkgs mapping for Debian package: libfoo1\n"));
        assert!(!text.contains("    libfoo1\n"));
    }

    #[test]
    fn rejects_unknown_format() {
        assert!(run(&["x.json".into(), "--format".into(), "zip".into()]).is_err());
    }
}
