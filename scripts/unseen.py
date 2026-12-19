"""Live test of two scripts the other tests never run: a jq/gzip/sha256sum pipeline and a pip package.

Usage: python3 -I scripts/unseen.py ./woym [--docker]
Needs Debian packages python3, jq, gzip, coreutils (and docker-cli for --docker), plus
`pip install --break-system-packages humanize` so humanize lands in /usr/local. Installs nothing itself.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

TOOLS = '''import subprocess


def run(*cmd, data=None):
    return subprocess.run(cmd, input=data, capture_output=True, check=True).stdout


rows = run("jq", "-r", '.[] | "\\\\(.id) \\\\(.item) x\\\\(.qty)"', "orders.json")
print(rows.decode(), end="")
packed = run("gzip", "-9", "-n", "-c", "orders.json")
print("gzip bytes:", len(packed))
print(run("sha256sum", data=packed).decode(), end="")
'''
ORDERS = [{"id": 1, "item": "kettle", "qty": 2}, {"id": 2, "item": "teapot", "qty": 5},
          {"id": 3, "item": "whisk", "qty": 11}]
SIZES = "import humanize\nfor n in (950, 48_000, 7_340_032, 5 * 2**30):\n    print(humanize.naturalsize(n))\n"


def main():
    if not __debug__:
        raise RuntimeError("tests require Python assertions")
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--docker", action="store_true")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    try:
        import humanize
        ok = humanize.__file__.startswith("/usr/local/lib/python3")
    except ImportError:
        ok = False
    if not ok:
        raise RuntimeError("prerequisite: pip install --break-system-packages humanize (system-wide, into /usr/local)")
    elevated = os.geteuid() == 0
    if elevated:
        uid, gid = int(os.environ["SUDO_UID"]), int(os.environ["SUDO_GID"])
        if not uid or not gid or args.docker:
            raise RuntimeError("use a normal user for Docker and a non-root workload")
        ordinary = dict(user=uid, group=gid, extra_groups=[])
    else:
        ordinary = {}

    def capture(root, script, *includes):
        options = [part for name in includes for part in ("--include", name)]
        before = set((root / ".woym").glob("run-*"))
        result = subprocess.run([*([] if elevated else ["sudo"]), binary, "capture", *options, "--", "python3", script],
                                cwd=root, stdout=subprocess.PIPE, text=True, check=True)
        out, = set((root / ".woym").glob("run-*")) - before
        return json.loads((out / "evidence.json").read_bytes()), out / "context", result.stdout

    def docker(context, label, expect_ok):
        image = f"woym-unseen-{label}-{context.parent.parent.parent.name}".lower()
        subprocess.run(["docker", "build", "-f", "-", "-t", image, "."], cwd=context,
                       input=(context / "Dockerfile").read_bytes(), check=True, capture_output=True)
        try:
            return subprocess.run(["docker", "run", "--rm", "--network=none", image], capture_output=True)
        finally:
            subprocess.run(["docker", "image", "rm", image], check=True, capture_output=True)

    with tempfile.TemporaryDirectory(prefix="woym-unseen-") as tmp:
        if elevated:
            os.chown(tmp, uid, gid)
        tools, pip = Path(tmp, "tools"), Path(tmp, "pip")
        for root in (tools, pip):
            root.mkdir()
            if elevated:
                os.chown(root, uid, gid)
        (tools / "tools.py").write_text(TOOLS)
        (tools / "orders.json").write_text(json.dumps(ORDERS))
        (pip / "sizes.py").write_text(SIZES)
        for path in (*tools.iterdir(), *pip.iterdir()):
            path.chmod(0o644)

        expected = subprocess.run(["python3", "tools.py"], cwd=tools, capture_output=True, check=True, **ordinary)
        assert expected.stdout.startswith(b"1 kettle x2\n") and b"gzip bytes:" in expected.stdout
        report, context, _ = capture(tools, "tools.py", "tools.py", "orders.json")
        assert {p["package"] for p in report["providers"]} == {"jq", "gzip", "coreutils"}, report["providers"]
        assert {"tools.py", "orders.json"} <= set(report["observed"]), report["observed"]
        recipe = (context / "Dockerfile").read_text()
        assert all(name in recipe for name in ("jq", "gzip", "coreutils")), recipe
        replay = subprocess.run(["python3", "tools.py"], cwd=context, capture_output=True, **ordinary)
        assert replay.returncode == 0 and replay.stdout == expected.stdout, "host replay differs"
        if args.docker:
            actual = docker(context, "tools", True)
            assert actual.returncode == 0 and actual.stdout == expected.stdout, actual.stderr
        print("PASS   unseen CLI pipeline: jq, gzip and coreutils mapped, "
              + ("image matched offline" if args.docker else "host replay matched"))

        report, context, out = capture(pip, "sizes.py", "sizes.py")
        assert report["providers"] == [], report["providers"]
        (path, kind), = report["review"].items()
        assert path.endswith("/dist-packages/humanize") and kind == "local", report["review"]
        lines = out.splitlines()
        assert any(l.startswith("Review") and "humanize" in l for l in lines), out
        assert any(l.startswith("Warning") for l in lines), out
        if args.docker:
            actual = docker(context, "pip", False)
            assert actual.returncode and b"ModuleNotFoundError" in actual.stderr and b"humanize" in actual.stderr
        print("PASS   unseen pip package: humanize flagged for review, "
              + ("offline image failed without it" if args.docker else "kept out of the Dockerfile"))


if __name__ == "__main__":
    main()
