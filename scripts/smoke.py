"""Run on Linux as a normal user with sudo, or via sudo with SUDO_UID/GID."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def verify(expected, actual):
    if not expected.stdout or expected.returncode != 0:
        raise RuntimeError("working command did not produce a usable baseline")
    if actual.returncode != expected.returncode or actual.stdout != expected.stdout:
        raise RuntimeError("exit status or output bytes differ")


def main():
    if not __debug__:
        raise RuntimeError("tests require Python assertions")
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--docker", action="store_true")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    elevated = os.geteuid() == 0
    if elevated:
        uid, gid = int(os.environ["SUDO_UID"]), int(os.environ["SUDO_GID"])
        if not uid or not gid or args.docker:
            raise RuntimeError("use a normal user for Docker and a non-root workload")
        ordinary = dict(user=uid, group=gid, extra_groups=[])
    else:
        ordinary = {}

    def run(*cmd, check=True, **kwargs):
        return subprocess.run(cmd, cwd=root, capture_output=True, check=check, **ordinary, **kwargs)

    def capture(script, *includes):
        prefix = [] if elevated else ["sudo"]
        options = [part for name in includes for part in ("--include", name)]
        before = set((root / ".woym").glob("run-*"))
        result = subprocess.run([*prefix, binary, "capture", *options, "--", "python3", script],
                                cwd=root, stdout=subprocess.PIPE)
        result.check_returncode()
        out, = set((root / ".woym").glob("run-*")) - before
        return json.loads((out / "evidence.json").read_bytes()), out / "context"

    with tempfile.TemporaryDirectory(prefix="woym-") as tmp:
        root = Path(tmp)
        if elevated:
            os.chown(root, uid, gid)
        for name in ("report.py", "message.txt"):
            shutil.copyfile(Path(__file__).resolve().parents[1] / "examples/report" / name, root / name)
        (root / "unrelated.txt").write_text("must stay outside")
        expected = run("/usr/bin/python3", "report.py")
        missing = run("/usr/bin/python3", "report.py", env={"PATH": "/nonexistent"}, check=False)
        assert missing.returncode and b"FileNotFoundError" in missing.stderr and b"figlet" in missing.stderr
        report, empty = capture("report.py")
        assert not empty.exists() and report["observed"] == ["message.txt", "report.py"]
        report, context = capture("report.py", "report.py", "message.txt")
        assert [p["package"] for p in report["providers"]] == ["figlet"]
        assert sorted(p.name for p in context.iterdir()) == ["Dockerfile", "message.txt", "report.py"]
        recipe = (context / "Dockerfile").read_bytes()
        assert b"figlet" in recipe
        verify(expected, subprocess.run(["/usr/bin/python3", "report.py"], cwd=context, capture_output=True, **ordinary))
        for status, output in [(0, expected.stdout + b"\n"), (1, expected.stdout)]:
            try:
                verify(expected, subprocess.CompletedProcess([], status, output))
            except RuntimeError:
                continue
            raise RuntimeError("bad replay accepted")
        print("PASS   missing helper, observed files, reviewed context and host output comparison")

        if args.docker:
            docker_check(root, context, expected)

        (root / "report.py").write_text("print(open('message.txt').read())\n")
        plain, new = capture("report.py", "report.py", "message.txt")
        assert plain["providers"] == [] and b"figlet" not in (new / "Dockerfile").read_bytes()
        assert (context / "Dockerfile").read_bytes() == recipe
        print("PASS   removing the call removed the package, previous output unchanged")

        (root / "data").mkdir()
        (root / "data/words.txt").write_text("one two three\n")
        (root / "count.py").write_text(
            "import subprocess\n"
            "with open('data/words.txt') as data:\n"
            "    subprocess.run(['wc', '-w'], stdin=data, check=True)\n")
        second, files = capture("count.py", "data/words.txt", "count.py")
        assert [p["package"] for p in second["providers"]] == ["coreutils"]
        assert (files / "data/words.txt").is_file()
        print("PASS   unrelated word counter, nested data file and wc mapped to coreutils")


def docker_check(root, context, expected):
    tag = "woym-demo-" + root.name
    generated = (context / "Dockerfile").read_bytes()
    base = generated.splitlines()[0]
    assert base in (b"FROM debian:12-slim", b"FROM debian:13-slim")
    baseline = base + b"""
RUN apt-get update && apt-get install -y --no-install-recommends python3
WORKDIR /app
COPY report.py message.txt ./
CMD ["python3", "report.py"]
"""
    for label, recipe in [("baseline", baseline), ("generated", generated)]:
        image = f"{tag}:{label}"
        subprocess.run(["docker", "build", "-f", "-", "-t", image, "."], cwd=context, input=recipe, check=True)
        try:
            actual = subprocess.run(["docker", "run", "--rm", "--network=none", image], capture_output=True)
            if label == "baseline":
                assert actual.returncode and b"FileNotFoundError" in actual.stderr and b"figlet" in actual.stderr
            else:
                verify(expected, actual)
        finally:
            subprocess.run(["docker", "image", "rm", image], check=True)
    print("PASS   clean image failed on figlet, generated image matched offline")


if __name__ == "__main__":
    main()
