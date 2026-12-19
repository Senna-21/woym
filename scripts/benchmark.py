"""Local Linux benchmark. Run with sudo from a trusted checkout, see BENCHMARKS.md."""
import argparse
import json
import os
from pathlib import Path
import platform
import resource
import statistics
import subprocess
import sys
import tempfile
import time

ENV = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", "PYTHONDONTWRITEBYTECODE": "1"}
TRACE = "execve,execveat,open,openat,openat2,chdir,fchdir,fork,vfork,clone,clone3"
MODES = ("plain", "strace", "strace-filter", "woym")
# Each body validates its work, including when WOYM discards stdout.
CASES = {
    "banner": ("""from pathlib import Path
import subprocess
msg = Path("message.txt").read_text().strip()
banner = subprocess.check_output(["figlet", "-f", "standard", msg])
if not banner.strip():
    raise ValueError("empty banner")
""", {"message.txt": "WOYM\n"}, ["figlet"]),
    "opens": ("""for i in range(5000):
    with open("row.txt", "rb") as row:
        if row.read() != b"row":
            raise ValueError("bad row")
""", {"row.txt": "row"}, []),
    "yaml": ("""import yaml
with open("config.yaml") as config:
    if yaml.safe_load(config) != {"enabled": True}:
        raise ValueError("bad config")
""", {"config.yaml": "enabled: true\n"}, ["python3-yaml"]),
}
# Size-parameterised families, named <family>-<N>.
FAMILIES = {
    "opens": ("""for i in range({n}):
    with open("row.txt", "rb") as row:
        if row.read() != b"row":
            raise ValueError("bad row")
""", {"row.txt": "row"}),
    "stats": ("""import os
with open("row.txt", "rb") as row:  # WOYM requires every included file to be opened
    row.read()
for i in range({n}):
    if os.stat("row.txt").st_size != 3:
        raise ValueError("bad size")
""", {"row.txt": "row"}),
    "compute": ("""total = sum(i * i for i in range({n}))
if total != ({n} - 1) * {n} * (2 * {n} - 1) // 6:
    raise ValueError("bad sum")
""", {}),
}


def spec(case):
    if case in CASES:
        return CASES[case]
    family, _, n = case.partition("-")
    if family not in FAMILIES or not n.isdigit() or int(n) < 1:
        raise SystemExit(f"unknown case {case!r}")
    body, extra = FAMILIES[family]
    return body.replace("{n}", n), extra, []


def once(binary, mode, case, uid, gid):
    body, extra, expected = spec(case)
    with tempfile.TemporaryDirectory(prefix="woym-bench-") as temp:
        root = Path(temp)
        script = ("from time import perf_counter_ns\nstart = perf_counter_ns()\n" + body
                  + "\nelapsed = perf_counter_ns() - start\n"
                  + "with open('timing', 'w') as out:\n    out.write(str(elapsed))\n")
        inputs = {"work.py": script, **extra}
        for name, data in inputs.items():
            (root / name).write_text(data)
            (root / name).chmod(0o644)
        os.chown(root, uid, gid)
        cmd = ["/usr/bin/python3", "work.py"]
        opts = dict(user=uid, group=gid, extra_groups=[], env=ENV)
        if mode == "woym":
            includes = [s for name in inputs for s in ("--include", name)]
            cmd = [binary, "capture", *includes, "--", "python3", "work.py"]
            opts = dict(env={**ENV, "SUDO_UID": str(uid), "SUDO_GID": str(gid)})
        elif mode.startswith("strace"):
            flags = ["--seccomp-bpf"] if mode == "strace-filter" else []
            cmd = ["strace", "-f", "-qq", *flags, "-e", "trace=" + TRACE,
                   "-o", "/dev/null", *cmd]

        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        start = time.perf_counter_ns()
        subprocess.run(cmd, cwd=root, check=True, stdin=subprocess.DEVNULL,
                       stdout=subprocess.DEVNULL, **opts)
        wall = time.perf_counter_ns() - start
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpu = after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime
        sample = dict(wall_ms=round(wall / 1e6, 3), cpu_ms=round(cpu * 1000, 3),
                      body_ms=round(int((root / "timing").read_text()) / 1e6, 3))
        if mode == "woym":
            out = root / ".woym/run-0001"
            evidence = json.loads((out / "evidence.json").read_text())
            if evidence["observed"] != sorted(inputs) or evidence["approved"] != sorted(inputs):
                raise RuntimeError("unexpected input coverage")
            recipe = (out / "context/Dockerfile").read_text()
            packages = recipe.split("--no-install-recommends ", 1)[1].split(" &&", 1)[0].split()
            sample["packages"] = packages
            sample["matches"] = packages == sorted(["python3", *expected])
        return sample


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--rounds", type=int, default=8)
    parser.add_argument("--cases", nargs="+", help="original names or <family>-<N>")
    parser.add_argument("--sweep", nargs="+", choices=FAMILIES, help="families to run over --sizes")
    parser.add_argument("--sizes", nargs="+", type=int, default=[])
    parser.add_argument("--modes", nargs="+", choices=MODES, default=list(MODES))
    parser.add_argument("--label", required=True)
    args = parser.parse_args()
    cases = list(args.cases or [])
    cases += [f"{f}-{n}" for f in args.sweep or [] for n in args.sizes]
    cases = cases or list(CASES)
    for case in cases:
        spec(case)
    modes = tuple(args.modes)
    binary = args.binary.resolve(strict=True)
    uid, gid = int(os.environ["SUDO_UID"]), int(os.environ["SUDO_GID"])
    if uid <= 0 or gid <= 0 or os.geteuid() or args.rounds < 1:
        parser.error("use sudo from an ordinary account and positive --rounds")
    report = dict(label=args.label, kernel=platform.release(), python=platform.python_version(),
                  debian=Path("/etc/debian_version").read_text().strip(),
                  strace=subprocess.check_output(["strace", "-V"], text=True).splitlines()[0],
                  rounds=args.rounds, modes=modes, cases={})
    for case in cases:
        results = report["cases"][case] = {m: [] for m in modes}
        # One full warm-up. Rotate start positions to balance ordering effects.
        for i in range(-1, args.rounds):
            order = modes[i % len(modes):] + modes[:i % len(modes)]
            for mode in order:
                sample = once(binary, mode, case, uid, gid)
                if i >= 0:
                    results[mode].append(sample)
        for mode, rows in results.items():
            medians = [statistics.median(row[key] for row in rows)
                       for key in ("wall_ms", "body_ms", "cpu_ms")]
            print(case, mode, "wall/body/cpu ms", *[round(x, 3) for x in medians],
                  "packages", rows[-1].get("packages", "-"), file=sys.stderr)
    print(json.dumps(report, indent=2))
    if not all(row["matches"] for result in report["cases"].values() for row in result.get("woym", [])):
        raise SystemExit("At least one recipe is missing or has unexpected packages.")


if __name__ == "__main__":
    main()
