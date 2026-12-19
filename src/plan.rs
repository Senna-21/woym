use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Default)]
pub struct Observations {
    pub execs: BTreeSet<PathBuf>,
    pub reads: BTreeSet<PathBuf>,
    pub failed: usize,
}

pub fn relative(name: &str) -> Result<String> {
    ensure!(
        name.split('/').all(|s| !s.is_empty()
            && !s.starts_with(['.', '-'])
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))),
        "use a plain relative path without hidden components"
    );
    Ok(name.to_string())
}

pub fn checked(root: &Path, name: &str) -> Result<PathBuf> {
    let file = root.join(relative(name)?);
    ensure!(
        file.canonicalize()? == file && file.is_file(),
        "expected a regular project file without symlinks"
    );
    Ok(file)
}

#[derive(Debug, Serialize, Deserialize, Ord, PartialOrd, Eq, PartialEq)]
pub(crate) struct Provider {
    pub(crate) requested: String,
    pub(crate) resolved: String,
    pub(crate) package: String,
    pub(crate) version: String,
}

fn package_for(path: &str) -> Option<String> {
    let output = Command::new("/usr/bin/dpkg-query")
        .args(["-S", "--", path])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let (owner, target) = text.trim_end().split_once(": ")?;
    if target != path {
        return None;
    }
    let name = owner.split(':').next()?;
    valid_package(name).then(|| name.to_string())
}

fn valid_package(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+.-".contains(&c))
}

fn package_version(package: &str) -> Result<String> {
    let output = Command::new("/usr/bin/dpkg-query")
        .args(["-W", "-f=${Version}", "--", package])
        .output()?;
    ensure!(output.status.success(), "package version unavailable");
    Ok(String::from_utf8(output.stdout)?)
}

fn resolve(exe: &Path) -> Result<Provider> {
    let resolved = exe.canonicalize()?;
    let system_name = |path: &Path| -> Result<String> {
        ensure!(
            path.starts_with("/usr/bin") || path.starts_with("/bin"),
            "unknown executable outside system bin directories"
        );
        Ok(format!(
            "/{}",
            relative(path.strip_prefix("/")?.to_str().context("path")?)?
        ))
    };
    let requested = system_name(exe)?;
    let resolved = system_name(&resolved)?;
    let package = package_for(&requested)
        .or_else(|| package_for(&resolved))
        .context("unresolved executable package, review required")?;
    let version = package_version(&package)?;
    Ok(Provider {
        requested,
        resolved,
        package,
        version,
    })
}

const DIST: &str = "/usr/lib/python3/dist-packages";

// Debian owns the source of a cached import. Python creates the .pyc locally.
pub(crate) fn module_source(path: &Path) -> Option<PathBuf> {
    let rel = path.strip_prefix(DIST).ok()?;
    relative(rel.to_str()?).ok()?;
    match path.extension()?.to_str()? {
        "py" | "so" => Some(path.to_owned()),
        "pyc" if path.parent()?.ends_with("__pycache__") => {
            let (stem, tag) = path.file_name()?.to_str()?.split_once(".cpython-")?;
            if stem.is_empty() || !tag.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            Some(path.parent()?.parent()?.join(format!("{stem}.py")))
        }
        _ => None,
    }
}

// Python packages outside Debian are not in the Dockerfile. Return the kind of
// location and the package entry (packages directory plus its first child).
pub(crate) fn review_item(path: &Path) -> Option<(&'static str, PathBuf)> {
    use std::path::Component;
    if !path.is_absolute() || path.starts_with(DIST) {
        return None;
    }
    let parts: Vec<_> = path.components().collect();
    let at = parts.iter().position(
        |c| matches!(c, Component::Normal(n) if *n == "site-packages" || *n == "dist-packages"),
    )?;
    let entry: PathBuf = parts.get(..at + 2)?.iter().collect();
    let prefix: Vec<_> = parts[1..at]
        .iter()
        .map(|c| c.as_os_str().to_str().unwrap_or(""))
        .collect();
    let python = |n: &str| n.starts_with("python3");
    let kind = match prefix.as_slice() {
        ["usr", "local", "lib", n] if python(n) => "local",
        ["root", ".local", "lib", n] if python(n) => "user",
        ["home", _, ".local", "lib", n] if python(n) => "user",
        _ => "other",
    };
    Some((kind, entry))
}

#[cfg(test)]
pub(crate) fn review_location(path: &Path) -> Option<&'static str> {
    review_item(path).map(|(kind, _)| kind)
}

// Resolve many files from one import in batches. Keep one piece of evidence
// per package in the report, including the path actually seen by the tracer.
fn module_providers(reads: &BTreeMap<String, String>) -> Result<BTreeSet<Provider>> {
    let mut owners = BTreeMap::new();
    let names: Vec<_> = reads.keys().collect();
    for batch in names.chunks(128) {
        let output = Command::new("/usr/bin/dpkg-query")
            .args(["-S", "--"])
            .args(batch)
            .env("LC_ALL", "C")
            .output()?;
        ensure!(
            output.status.success(),
            "unowned Python module in Debian dist-packages, review required"
        );
        for line in std::str::from_utf8(&output.stdout)?.lines() {
            let (owner, path) = line.split_once(": ").context("unexpected module lookup")?;
            let name = owner.split(':').next().context("missing package")?;
            ensure!(
                valid_package(name) && reads.contains_key(path),
                "ambiguous module provider"
            );
            owners
                .entry(name.to_owned())
                .or_insert_with(|| path.to_owned());
        }
    }
    owners
        .into_iter()
        .map(|(package, resolved)| {
            let version = package_version(&package)?;
            Ok(Provider {
                requested: reads[&resolved].clone(),
                resolved,
                package,
                version,
            })
        })
        .collect()
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Evidence {
    pub(crate) schema: u8,
    pub(crate) backend: String,
    pub(crate) debian: u8,
    pub(crate) script: String,
    pub(crate) providers: BTreeSet<Provider>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) python_modules: BTreeSet<Provider>,
    pub(crate) observed: BTreeSet<String>,
    pub(crate) approved: BTreeSet<String>,
    failed_lookups: usize,
    outside_project: usize,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) review: BTreeMap<String, String>,
}

impl Evidence {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        let evidence: Self =
            serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))?;
        ensure!(
            evidence.schema == 1 && matches!(evidence.debian, 12 | 13),
            "unsupported evidence"
        );
        Ok(evidence)
    }

    /// Debian packages the evidence proves, as name -> version.
    pub(crate) fn debian_packages(&self) -> BTreeMap<String, String> {
        self.providers
            .iter()
            .chain(&self.python_modules)
            .map(|p| (p.package.clone(), p.version.clone()))
            .collect()
    }

    /// Executables the traced run started, by requested path.
    pub(crate) fn executables(&self) -> BTreeSet<String> {
        self.providers.iter().map(|p| p.requested.clone()).collect()
    }

    pub(crate) fn render(&self) -> Result<String> {
        ensure!(
            self.schema == 1 && matches!(self.debian, 12 | 13),
            "unsupported evidence"
        );
        ensure!(
            self.approved.contains(&self.script),
            "script needs approval"
        );
        let mut packages = BTreeSet::from(["python3"]);
        for p in self.providers.iter().chain(&self.python_modules) {
            ensure!(valid_package(&p.package), "invalid package");
            packages.insert(&p.package);
        }
        let pkgs = packages.into_iter().collect::<Vec<_>>().join(" ");
        let mut recipe = format!(
            "FROM debian:{}-slim\nRUN apt-get update && apt-get install -y --no-install-recommends {pkgs} && rm -rf /var/lib/apt/lists/*\nWORKDIR /app\n",
            self.debian
        );
        for file in &self.approved {
            relative(file)?;
            ensure!(
                !file
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .eq_ignore_ascii_case("Dockerfile"),
                "reserved output name"
            );
            ensure!(
                self.observed.contains(file),
                "approved file was not observed"
            );
            recipe.push_str(&format!("COPY [\"{file}\", \"/app/{file}\"]\n"));
        }
        recipe.push_str(&format!("CMD [\"python3\", \"{}\"]\n", self.script));
        Ok(recipe)
    }
}

fn fresh(root: &Path) -> Result<PathBuf> {
    let dir = root.join(".woym");
    match fs::create_dir(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure!(dir.symlink_metadata()?.is_dir(), "unsafe output directory")
        }
        other => other?,
    }
    for i in 1..=99999 {
        let out = dir.join(format!("run-{i:04}"));
        match fs::create_dir(&out) {
            Ok(()) => return Ok(out),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    bail!("no free run directory")
}

pub fn finish(
    root: PathBuf,
    script: String,
    approved: Vec<String>,
    seen: Observations,
) -> Result<()> {
    let debian = fs::read_to_string("/etc/debian_version")?
        .split('.')
        .next()
        .context("Debian version")?
        .parse()?;
    let mut observed = BTreeSet::new();
    let mut outside_project = 0;
    let mut modules = BTreeMap::new();
    let mut review = BTreeMap::new();
    for path in seen.reads {
        let full = root.join(path);
        if let Ok(candidate) = full.strip_prefix(&root) {
            if full.is_dir() {
                continue;
            }
            let name = relative(candidate.to_str().context("non-UTF8 input")?)?;
            checked(&root, &name)?;
            observed.insert(name);
        } else if let Some(source) = module_source(&full) {
            modules.insert(
                source.to_string_lossy().into_owned(),
                full.to_string_lossy().into_owned(),
            );
        } else if let Some((kind, entry)) = review_item(&full) {
            review.insert(entry.to_string_lossy().into_owned(), kind.to_owned());
        } else {
            outside_project += 1;
        }
    }
    let mut providers = BTreeSet::new();
    for exe in seen.execs {
        if exe != Path::new("/usr/bin/python3") {
            providers.insert(resolve(&exe)?);
        }
    }
    let evidence = Evidence {
        schema: 1,
        backend: "aya".into(),
        debian,
        script,
        providers,
        python_modules: module_providers(&modules)?,
        observed,
        approved: approved.into_iter().collect(),
        failed_lookups: seen.failed,
        outside_project,
        review,
    };
    for p in &evidence.providers {
        println!(
            "Executed  {} -> {}\nPackage   {} ({})",
            p.requested, p.resolved, p.package, p.version
        );
    }
    for p in &evidence.python_modules {
        println!(
            "Module    {} -> {}\nPackage   {} ({})",
            p.requested, p.resolved, p.package, p.version
        );
    }
    let out = fresh(&root)?;
    fs::write(
        out.join("evidence.json"),
        serde_json::to_vec_pretty(&evidence)?,
    )?;
    println!("Evidence  {}", out.display());
    for file in &evidence.observed {
        println!(
            "{:9} {}",
            if evidence.approved.contains(file) {
                "Approved"
            } else {
                "Review"
            },
            file
        );
    }
    for (path, kind) in &evidence.review {
        println!(
            "{:9} {path} (pip package, {kind}; not in the Dockerfile)",
            "Review"
        );
    }
    println!(
        "Coverage  One execution. {} non-project paths and {} failed lookups omitted.",
        outside_project, seen.failed
    );
    if evidence.approved.is_empty() {
        println!(
            "Review observed files and repeat capture with --include FILE for each approved file."
        );
        return Ok(());
    }
    let recipe = evidence.render()?;
    let context = out.join("context");
    fs::create_dir(&context)?;
    for name in &evidence.approved {
        let source = checked(&root, name)?;
        let dest = context.join(name);
        fs::create_dir_all(dest.parent().context("parent")?)?;
        let mut file = fs::File::create_new(dest)?;
        std::io::copy(&mut fs::File::open(source)?, &mut file)?;
    }
    use std::io::Write;
    fs::File::create_new(context.join("Dockerfile"))?.write_all(recipe.as_bytes())?;
    println!("Recipe    {}/Dockerfile", context.display());
    if !evidence.review.is_empty() {
        println!(
            "Warning   {} Python package(s) outside Debian are missing from the Dockerfile. Add them before relying on it.",
            evidence.review.len()
        );
    }
    Ok(())
}
