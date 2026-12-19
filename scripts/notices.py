"""Collect the notices for the locked Linux and embedded Rust dependencies."""
import json
from pathlib import Path
import subprocess


def dependencies(manifest):
    command = ["cargo", "metadata", "--locked", "--offline", "--format-version", "1",
               "--filter-platform", "x86_64-unknown-linux-gnu", "--manifest-path", manifest]
    data = json.loads(subprocess.check_output(command))
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    packages = {p["id"]: p for p in data["packages"]}
    seen = set()
    pending = [data["resolve"]["root"]]
    while pending:
        key = pending.pop()
        if key in seen:
            continue
        seen.add(key)
        for dep in nodes[key]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                pending.append(dep["pkg"])
        package = packages[key]
        if package["source"]:
            yield (package["name"], package["version"]), Path(package["manifest_path"]).parent


crates = dict(dependencies("Cargo.toml"))
crates.update(dependencies("ebpf/Cargo.toml"))
aya = next(path for (name, _), path in crates.items() if name == "aya")
for (name, version), path in sorted(crates.items()):
    # The Aya eBPF subcrates use the project's shared license.
    if name.startswith("aya-ebpf") and not (path / "LICENSE-MIT").exists():
        path = aya
    notice = next((path / f for f in ("LICENSE-MIT", "LICENSE") if (path / f).is_file()), None)
    if notice is None:
        raise SystemExit(f"License needs review for {name} {version}")
    print(f"=== {name} {version} ===\n")
    print(notice.read_text(encoding="utf-8"))
    if (path / "LICENSE-UNICODE").is_file():
        print((path / "LICENSE-UNICODE").read_text(encoding="utf-8"))
