use crate::plan::{self, Observations};
use anyhow::{Context, Result, bail, ensure};
use aya::{
    Ebpf,
    maps::{Array, HashMap, RingBuf},
    programs::{TracePoint, trace_point::TracePointLink},
};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

const USAGE: &str = "woym capture [--include FILE]... -- python3 SCRIPT.py
Run a trusted script once. Only explicitly included files enter the build context.
Use sudo on Linux x86_64 with tracefs. The script runs as the invoking user.";

fn field(event: &str, name: &str) -> Result<u32> {
    let raw = fs::read_to_string(format!("/sys/kernel/tracing/events/{event}/format"))
        .with_context(|| format!("cannot read tracefs event {event}"))?;
    for line in raw.lines() {
        if line
            .split(';')
            .next()
            .is_some_and(|s| s.ends_with(&format!(" {name}")))
        {
            return Ok(line
                .split("offset:")
                .nth(1)
                .context("offset")?
                .split(';')
                .next()
                .context("value")?
                .parse()?);
        }
    }
    bail!("missing tracepoint field {event}/{name}")
}

fn load() -> Result<(Ebpf, Vec<TracePointLink>)> {
    ensure!(
        cfg!(target_arch = "x86_64"),
        "only x86_64 Linux is supported"
    );
    for (event, name, offset) in [
        ("raw_syscalls/sys_enter", "id", 8),
        ("raw_syscalls/sys_enter", "args[6]", 16),
        ("raw_syscalls/sys_exit", "id", 8),
        ("raw_syscalls/sys_exit", "ret", 16),
    ] {
        ensure!(
            field(event, name)? == offset,
            "unsupported event layout: {event}"
        );
    }
    #[cfg(not(test))]
    let object = aya::include_bytes_aligned!(env!("WOYM_BPF", "build with bash scripts/build.sh"));
    #[cfg(test)]
    let object: &[u8] = &[];
    let mut bpf = Ebpf::load(object)?;
    let mut offset =
        Array::<_, u32>::try_from(bpf.map_mut("CHILD_OFFSET").context("child offset")?)?;
    offset.set(0, field("sched/sched_process_fork", "child_pid")?, 0)?;
    let mut links = Vec::new();
    for (program, group, events) in [
        ("fork", "sched", &["sched_process_fork"][..]),
        ("exit_task", "sched", &["sched_process_exit"]),
        ("sys_enter", "raw_syscalls", &["sys_enter"]),
        ("sys_exit", "raw_syscalls", &["sys_exit"]),
    ] {
        let tp: &mut TracePoint = bpf.program_mut(program).context("tracepoint")?.try_into()?;
        tp.load().with_context(|| format!("loading {program}"))?;
        for event in events {
            let id = tp
                .attach(group, event)
                .with_context(|| format!("attaching {event}"))?;
            links.push(tp.take_link(id)?);
        }
    }
    Ok((bpf, links))
}

// Drop privileges before running any workload or writing any project output.
fn drop_privileges() -> Result<()> {
    let uid: u32 = env::var("SUDO_UID")
        .context("run via sudo from a regular account")?
        .parse()?;
    let gid: u32 = env::var("SUDO_GID")?.parse()?;
    ensure!(uid != 0 && gid != 0, "refusing to run the script as root");
    // SAFETY: single-threaded, before spawning the child. Zero groups needs no buffer.
    unsafe {
        ensure!(
            libc::setgroups(0, std::ptr::null()) == 0
                && libc::setgid(gid) == 0
                && libc::setuid(uid) == 0
                && libc::geteuid() == uid,
            "could not drop privileges"
        );
    }
    Ok(())
}

#[derive(Default)]
struct Decoder {
    pending: BTreeMap<(u32, u32), (PathBuf, i64)>,
    // Paths behind descriptors this task opened, to resolve openat(dirfd, ...).
    opened: BTreeMap<(u32, i32), PathBuf>,
    seen: Observations,
}

// Join without touching the filesystem. Refuse "..", which could leave the
// directory the descriptor named.
fn join(base: &std::path::Path, rest: &std::path::Path) -> Result<PathBuf> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in base.join(rest).components() {
        match part {
            Component::CurDir => {}
            Component::Normal(_) | Component::RootDir => out.push(part),
            _ => bail!("parent directory in a relative open"),
        }
    }
    Ok(if out.as_os_str().is_empty() {
        ".".into()
    } else {
        out
    })
}

impl Decoder {
    fn event(&mut self, bytes: &[u8]) -> Result<()> {
        ensure!(bytes.len() == 272, "unexpected event size");
        let tid = u32::from_ne_bytes(bytes[0..4].try_into()?);
        let kind = u32::from_ne_bytes(bytes[4..8].try_into()?);
        let value = i64::from_ne_bytes(bytes[8..16].try_into()?);
        match kind {
            1 | 3 => {
                let end = bytes[16..]
                    .iter()
                    .position(|&b| b == 0)
                    .context("truncated event")?;
                let path = std::str::from_utf8(&bytes[16..16 + end])?;
                ensure!(
                    self.pending
                        .insert((tid, kind), (path.into(), value))
                        .is_none(),
                    "unpaired entry"
                );
            }
            2 | 4 => {
                let (mut path, meta) = self
                    .pending
                    .remove(&(tid, kind - 1))
                    .with_context(|| format!("unpaired return kind {kind} result {value}"))?;
                if value < 0 {
                    self.seen.failed += 1;
                    return Ok(());
                }
                if kind == 4 && path.as_os_str().is_empty() {
                    let end = bytes[16..]
                        .iter()
                        .position(|&b| b == 0)
                        .context("truncated retry")?;
                    path = std::str::from_utf8(&bytes[16..16 + end])?.into();
                }
                ensure!(
                    !path.as_os_str().is_empty(),
                    "unreadable or truncated successful path, kind {kind}, result {value}"
                );
                if kind == 2 {
                    self.seen.execs.insert(path);
                } else {
                    let flags = (meta >> 32) as i32;
                    let dirfd = meta as i32;
                    if path.is_relative() && dirfd != libc::AT_FDCWD {
                        let base = self
                            .opened
                            .get(&(tid, dirfd))
                            .context("relative open through an unknown directory")?;
                        path = join(base, &path)?;
                    }
                    self.opened.insert((tid, value as i32), path.clone());
                    if flags & (libc::O_DIRECTORY | libc::O_PATH) != 0
                        || flags & libc::O_ACCMODE == libc::O_WRONLY
                    {
                        return Ok(());
                    }
                    self.seen.reads.insert(path);
                }
            }
            _ => bail!("unsupported directory change, open or exec variant"),
        }
        Ok(())
    }
}

pub fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    ensure!(args[0] == "capture", "{USAGE}");
    let mut rest = &args[1..];
    let mut approved = Vec::new();
    while rest.len() >= 2 && rest[0] == "--include" {
        approved.push(plan::relative(&rest[1])?);
        rest = &rest[2..];
    }
    ensure!(
        rest.len() == 3 && rest[0] == "--" && rest[1] == "python3" && rest[2].ends_with(".py"),
        "{USAGE}"
    );
    let script = plan::relative(&rest[2])?;
    let (mut bpf, links) = load()?;
    use std::os::unix::fs::MetadataExt;
    let ns = fs::metadata("/proc/self/ns/pid")?;
    let mut namespace = Array::<_, u64>::try_from(bpf.take_map("NAMESPACE").context("namespace")?)?;
    namespace.set(0, ns.dev(), 0)?;
    namespace.set(1, ns.ino(), 0)?;
    let mut start = HashMap::<_, u32, u32>::try_from(bpf.take_map("START").context("start")?)?;
    let tasks = HashMap::<_, u32, u32>::try_from(bpf.take_map("TASKS").context("tasks")?)?;
    let lost = Array::<_, u32>::try_from(bpf.take_map("LOST").context("lost")?)?;
    let mut events = RingBuf::try_from(bpf.take_map("EVENTS").context("events")?)?;
    drop_privileges()?;
    let root = env::current_dir()?;
    plan::checked(&root, &script)?;
    // The shell blocks until its ID is in the kernel map. No shell interpolation of user input.
    let gated = |command: &str, args: &[&str]| -> Result<std::process::Child> {
        Ok(Command::new("/bin/sh")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LANG", "C.UTF-8")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args(["-c", command, "woym"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?)
    };
    // Newer kernels can take effect a moment after attach returns. Trace a
    // throwaway program until its exec and file opens arrive, then discard it.
    let mut ready = false;
    for _ in 0..100 {
        let mut probe = gated("read -r go && exec /bin/true", &[])?;
        start.insert(probe.id(), 1, 0)?;
        probe.stdin.take().context("gate")?.write_all(b"go\n")?;
        probe.wait()?;
        let _ = start.remove(&probe.id());
        let mut kinds = 0u32;
        while let Some(data) = events.next() {
            if let Some(kind) = data.get(4..8) {
                kinds |= 1 << u32::from_ne_bytes(kind.try_into()?).min(31);
            }
        }
        if kinds & 0b11110 == 0b11110 {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    ensure!(
        ready && lost.get(&0, 0)? == 0 && tasks.keys().next().is_none(),
        "kernel probes did not become ready"
    );
    let mut child = gated(r#"read -r go && exec /usr/bin/python3 "$1""#, &[&script])?;
    start.insert(child.id(), 1, 0)?;
    child.stdin.take().context("gate")?.write_all(b"go\n")?;
    let mut decoder = Decoder::default();
    let mut status = None;
    let mut decode_error = None;
    loop {
        while let Some(data) = events.next() {
            if decode_error.is_none() {
                decode_error = decoder.event(&data).err();
            }
        }
        if let Some(outcome) = status {
            ensure!(outcome, "script failed, no Dockerfile produced");
            break;
        }
        status = child.try_wait()?.map(|status| status.success());
        if status.is_none() {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    if let Some(error) = decode_error {
        return Err(error);
    }
    ensure!(
        lost.get(&0, 0)? == 0 && decoder.pending.is_empty(),
        "incomplete capture or truncated path"
    );
    let remaining = tasks.keys().collect::<Result<Vec<_>, _>>()?;
    ensure!(
        remaining.is_empty(),
        "tasks still tracked: {remaining:?}, target {}, launches {}",
        child.id(),
        decoder.seen.execs.len()
    );
    // Each link close can wait for the kernel. Overlap those waits after
    // the last event, and join all cleanup before generating the recipe.
    std::thread::scope(|scope| {
        for link in links {
            std::thread::Builder::new().spawn_scoped(scope, move || drop(link))?;
        }
        Ok::<_, std::io::Error>(())
    })?;
    let gate = Array::<_, i64>::try_from(bpf.map("GATE").context("gate")?)?;
    let (matched, pid) = (gate.get(&0, 0)?, gate.get(&1, 0)?);
    drop(bpf);
    ensure!(
        !start.keys().any(|_| true),
        "launch {} never matched in this PID namespace ({matched} execs matched the namespace, last PID {pid})",
        child.id()
    );
    ensure!(
        decoder
            .seen
            .execs
            .contains(&PathBuf::from("/usr/bin/python3")),
        "Python execution missing"
    );
    plan::finish(root, script, approved, decoder.seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(tid: u32, kind: u32, value: i64, path: &str) -> [u8; 272] {
        let mut data = [0; 272];
        data[..4].copy_from_slice(&tid.to_ne_bytes());
        data[4..8].copy_from_slice(&kind.to_ne_bytes());
        data[8..16].copy_from_slice(&value.to_ne_bytes());
        data[16..16 + path.len()].copy_from_slice(path.as_bytes());
        data
    }

    #[test]
    fn interleaved_searches_exclude_failures_and_writes() {
        let mut d = Decoder::default();
        for record in [
            event(1, 1, 0, "/missing"),
            event(2, 3, libc::AT_FDCWD as u32 as i64, "data/input"),
            event(1, 2, -2, ""),
            event(2, 4, 3, ""),
            event(1, 1, 0, "/usr/bin/wc"),
            event(1, 2, 0, ""),
            event(1, 3, 1 << 32, "/output"),
            event(1, 4, 4, ""),
        ] {
            d.event(&record).unwrap();
        }
        assert_eq!(d.seen.execs, [PathBuf::from("/usr/bin/wc")].into());
        assert_eq!(d.seen.reads, [PathBuf::from("data/input")].into());
        assert_eq!(d.seen.failed, 1);
    }

    #[test]
    fn relative_opens_resolve_through_known_directories() {
        let dir = (libc::O_DIRECTORY as i64) << 32 | libc::AT_FDCWD as u32 as i64;
        let mut d = Decoder::default();
        for record in [
            event(1, 3, dir, "."),
            event(1, 4, 3, ""),
            event(1, 3, 3, "orders.json"),
            event(1, 4, 4, ""),
            event(1, 3, dir, "/etc"),
            event(1, 4, 5, ""),
            event(1, 3, 5, "./hostname"),
            event(1, 4, 6, ""),
        ] {
            d.event(&record).unwrap();
        }
        let reads = [PathBuf::from("orders.json"), PathBuf::from("/etc/hostname")];
        assert_eq!(d.seen.reads, reads.into());
        for (dirfd, path) in [(9, "x"), (3, "../x")] {
            d.event(&event(1, 3, dirfd, path)).unwrap();
            assert!(d.event(&event(1, 4, 7, "")).is_err());
        }
    }

    #[test]
    fn incomplete_records_are_rejected() {
        let mut d = Decoder::default();
        assert!(d.event(&[]).is_err());
        assert!(d.event(&event(1, 4, 0, "")).is_err());
        d.event(&event(2, 1, 0, "")).unwrap();
        assert!(d.event(&event(2, 2, 0, "")).is_err());
    }
}
