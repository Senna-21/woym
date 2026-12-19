use crate::plan::Evidence;
use anyhow::{Result, ensure};
use std::{collections::BTreeSet, path::Path};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub added: Vec<(&'static str, String)>,
    pub removed: Vec<(&'static str, String)>,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }
}

fn items(e: &Evidence) -> BTreeSet<(&'static str, String)> {
    let mut set = BTreeSet::new();
    for (name, version) in e.debian_packages() {
        set.insert(("package", format!("{name} {version}")));
    }
    for exe in e.executables() {
        set.insert(("executable", exe));
    }
    for file in &e.observed {
        set.insert(("file", file.clone()));
    }
    for path in e.review.keys() {
        set.insert(("pip package", path.clone()));
    }
    set
}

pub fn compare(a: &Evidence, b: &Evidence) -> Diff {
    let (a, b) = (items(a), items(b));
    Diff {
        removed: a.difference(&b).cloned().collect(),
        added: b.difference(&a).cloned().collect(),
    }
}

pub fn render(d: &Diff) -> String {
    if d.is_empty() {
        return "No differences.\n".into();
    }
    let mut out = String::new();
    for (sign, list) in [('+', &d.added), ('-', &d.removed)] {
        for (kind, name) in list {
            out.push_str(&format!("{sign} {kind}: {name}\n"));
        }
    }
    out.push_str(&format!(
        "{} added, {} removed\n",
        d.added.len(),
        d.removed.len()
    ));
    out
}

/// Returns true when the two files differ.
pub fn run(args: &[String]) -> Result<bool> {
    let mut exit_code = false;
    let mut files = Vec::new();
    for arg in args {
        if arg == "--exit-code" {
            exit_code = true;
        } else {
            files.push(arg);
        }
    }
    ensure!(
        files.len() == 2,
        "usage: woym diff [--exit-code] a.json b.json"
    );
    let a = Evidence::load(Path::new(files[0]))?;
    let b = Evidence::load(Path::new(files[1]))?;
    let d = compare(&a, &b);
    print!("{}", render(&d));
    Ok(exit_code && !d.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::evidence;

    #[test]
    fn identical_evidence_has_no_diff() {
        let a = evidence(&[("figlet", "2.2.5-3")], &["report.py"], &[]);
        let d = compare(&a, &a);
        assert!(d.is_empty());
        assert_eq!(render(&d), "No differences.\n");
    }

    #[test]
    fn reports_added_and_removed() {
        let a = evidence(&[("figlet", "2.2.5-3")], &["report.py"], &[]);
        let b = evidence(
            &[("jq", "1.7.1-6"), ("figlet", "2.2.6-1")],
            &["report.py", "in.txt"],
            &["/opt/v/lib/python3.13/site-packages/six.py"],
        );
        let text = render(&compare(&a, &b));
        assert!(text.contains("- package: figlet 2.2.5-3\n"));
        assert!(text.contains("+ package: figlet 2.2.6-1\n"));
        assert!(text.contains("+ package: jq 1.7.1-6\n"));
        assert!(text.contains("+ executable: /usr/bin/jq\n"));
        assert!(text.contains("+ file: in.txt\n"));
        assert!(text.contains("+ pip package: /opt/v/lib/python3.13/site-packages/six.py\n"));
        assert!(!text.contains("file: report.py"));
    }

    #[test]
    fn exit_code_flag_follows_difference() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, e: &Evidence| {
            let p = dir.path().join(name);
            std::fs::write(&p, serde_json::to_vec(e).unwrap()).unwrap();
            p.to_str().unwrap().to_owned()
        };
        let a = write("a.json", &evidence(&[("jq", "1")], &[], &[]));
        let b = write("b.json", &evidence(&[], &[], &[]));
        let go = |flag: bool, x: &str, y: &str| {
            let mut v = vec![x.to_owned(), y.to_owned()];
            if flag {
                v.push("--exit-code".into());
            }
            run(&v).unwrap()
        };
        assert!(go(true, &a, &b));
        assert!(!go(false, &a, &b));
        assert!(!go(true, &a, &a));
        assert!(run(&[a]).is_err());
    }
}
