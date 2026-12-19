"""Debian live tests. Invoke like smoke.py with the path to the WOYM binary."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def exercise(binary, script, files, owners, expected, misses=0, modules=()):
    elevated = os.geteuid() == 0
    ordinary = {}
    if elevated:
        uid, gid = int(os.environ["SUDO_UID"]), int(os.environ["SUDO_GID"])
        if uid <= 0 or gid <= 0:
            raise RuntimeError("set SUDO_UID and SUDO_GID to ordinary user IDs")
        ordinary = dict(user=uid, group=gid, extra_groups=[])

    def replay(directory):
        return subprocess.check_output(
            ["/usr/bin/python3", script], cwd=directory, **ordinary,
            env={"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", "PYTHONDONTWRITEBYTECODE": "1"},
        )

    with tempfile.TemporaryDirectory(prefix="woym-project-") as tmp:
        root = Path(tmp)
        for name, content in {**files, "unused.txt": "excluded"}.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
            path.chmod(0o644)
            if path.parent != root:
                path.parent.chmod(0o755)
        if elevated:
            os.chown(root, uid, gid)
        assert replay(root) == expected
        prefix = [] if elevated else ["sudo"]
        includes = [arg for name in files for arg in ("--include", name)]
        subprocess.run([*prefix, binary, "capture", *includes, "--", "python3", script],
                       check=True, cwd=root)
        out, = (root / ".woym").glob("run-*")
        report = json.loads((out / "evidence.json").read_bytes())
        assert report["script"] == script and report["backend"] == "aya"
        assert report["observed"] == report["approved"] == sorted(files), report
        assert report["failed_lookups"] >= misses, report
        providers = report["providers"]
        assert [(p["requested"], p["package"]) for p in providers] == sorted(owners.items()), providers
        for item in providers:
            assert item["version"] and item["resolved"] == os.path.realpath(item["requested"])
        imports = report.get("python_modules", [])
        assert {item["package"] for item in imports} == set(modules), imports
        for item in imports:
            assert item["version"] and item["resolved"].startswith("/usr/lib/python3/dist-packages/")

        context = out / "context"
        assert {str(p.relative_to(context)) for p in context.rglob("*") if p.is_file()} == (
            set(files) | {"Dockerfile"}
        )
        for name, content in files.items():
            assert (context / name).read_bytes() == content.encode()
        recipe = (context / "Dockerfile").read_text().splitlines()
        packages = " ".join(sorted({"python3", *owners.values(), *modules}))
        assert recipe == [
            f"FROM debian:{report['debian']}-slim",
            f"RUN apt-get update && apt-get install -y --no-install-recommends {packages} "
            "&& rm -rf /var/lib/apt/lists/*",
            "WORKDIR /app",
            *(f'COPY ["{name}", "/app/{name}"]' for name in sorted(files)),
            f'CMD ["python3", "{script}"]',
        ], recipe
        assert replay(context) == expected
        print("PASS  ", script, flush=True)


def main():
    if not __debug__:
        raise RuntimeError("tests require Python assertions")
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    binary = parser.parse_args().binary.resolve(strict=True)

    exercise(binary, "alerts.py", {
        "alerts.py": """import subprocess
subprocess.run(['/usr/bin/python3', 'worker.py'], check=True)
""",
        "worker.py": """import subprocess
subprocess.run(['grep', '^WARN', 'logs/events.txt'], check=True,
               env={'PATH': '/nonexistent:/usr/bin'})
""",
        "logs/events.txt": "INFO ready\nWARN low capacity\n",
    }, {"/usr/bin/grep": "grep"}, b"WARN low capacity\n", misses=1)

    exercise(binary, "inventory.py", {
        "inventory.py": """import subprocess
try:
    subprocess.run(['woym-absent-formatter'], check=True,
                   env={'PATH': '/nonexistent:/usr/bin'})
except FileNotFoundError:
    rows = subprocess.check_output(['sed', 's/^item://', 'stock.txt'])
    subprocess.run(['sort', '-u'], input=rows, check=True)
""",
        "stock.txt": "item:pear\nitem:apple\nitem:pear\n",
    }, {"/usr/bin/sed": "sed", "/usr/bin/sort": "coreutils"}, b"apple\npear\n", misses=2)

    exercise(binary, "greeting.py", {
        "greeting.py": """try:
    with open('local.txt') as source:
        print(source.read().strip())
except FileNotFoundError:
    with open('defaults/message.txt') as source:
        print(source.read().strip())
""",
        "defaults/message.txt": "welcome\n",
    }, {}, b"welcome\n", misses=1)

    exercise(binary, "settings.py", {
        "settings.py": """import yaml
with open("settings.yaml") as stream:
    print(yaml.safe_load(stream)["name"])
""",
        "settings.yaml": "name: demo\n",
    }, {}, b"demo\n", modules=("python3-yaml",))


if __name__ == "__main__":
    main()
