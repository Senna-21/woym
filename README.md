# WOYM · Works On Your Machine

A script that runs on your machine can fail on a fresh one because it depends on a program you installed long ago and forgot about. WOYM finds those dependencies. It watches one run of your script, works out which Debian packages it used, and writes a Dockerfile.

The demo is [five lines of Python](examples/report/report.py) that read a message and print a banner. Every import is from the standard library, but the banner is drawn by `figlet`, a separate program. Without it the script fails with `FileNotFoundError: 'figlet'`.

WOYM's report for that run:

```text
Executed  /usr/bin/figlet -> /usr/bin/figlet-figlet
Package   figlet (2.2.5-3+b2)
Approved  message.txt
Approved  report.py
```

The Dockerfile it writes includes the package:

```dockerfile
RUN apt-get update && apt-get install -y --no-install-recommends figlet python3 && rm -rf /var/lib/apt/lists/*
```

## Verification

[![Verify and build](https://github.com/Senna-21/woym/actions/workflows/verify.yml/badge.svg)](https://github.com/Senna-21/woym/actions/workflows/verify.yml)

The [Verify and build](.github/workflows/verify.yml) workflow builds WOYM on GitHub, then runs the demo in a Debian 13 container. A plain Python image must fail on the missing `figlet`. The image from WOYM's Dockerfile must run without network access and match the original run byte for byte, exit code included. The workflow then checks four more small projects, a `jq` and `gzip` pipeline whose image must also replay offline, and a script importing a pip package that must be flagged for review. The log shows every PASS line, like in the [first green run](https://github.com/Senna-21/woym/actions/runs/50487074309).

It passes on Debian 13 under WSL 2 (kernel 6.18) and on GitHub's runners (kernel 7.0). Each project is checked with one command and one input, so this doesn't cover every case.

## How it works

1. WOYM loads a small eBPF program into the kernel. The kernel runs it whenever a process starts a program or opens a file. It records only your script and the processes your script starts, and it doesn't pause the script on each call, so the script runs at close to normal speed.
2. For every program your script ran and every system Python module it imported, WOYM asks `dpkg` which package owns that file. `/usr/bin/figlet` belongs to `figlet`, PyYAML's files belong to `python3-yaml`, and so on.
3. WOYM lists the project files your script read. A file is copied into the build only after you approve it with `--include`.
4. WOYM writes a Dockerfile with those packages and your approved files, plus an `evidence.json` that records each decision.

WOYM flags anything it can't attribute to a Debian package. A module installed with pip, in `~/.local` or in a virtualenv produces a `Review` line and a warning that it is missing from the Dockerfile.

## Try it

Download the archive and its checksum from the [releases](https://github.com/Senna-21/woym/releases). You need Debian 13 on x86-64 with `python3`, `figlet`, `sudo` and a kernel with eBPF tracing. WOYM runs as root to load its tracer, so review the code and verify the download first. Releases built by the workflow come with a signed record of where they came from:

```sh
gh attestation verify woym-linux-x86_64.tar.gz -R Senna-21/woym
sha256sum -c woym-linux-x86_64.tar.gz.sha256
tar -xzf woym-linux-x86_64.tar.gz
cd woym-linux-x86_64
python3 scripts/smoke.py ./woym
```

For your own script, run WOYM twice from the script's folder. The first run lists the files it read. The second run includes the files you approve:

```sh
sudo /path/to/woym capture -- python3 my_script.py
sudo /path/to/woym capture --include my_script.py --include data.txt -- python3 my_script.py
```

Both runs execute your code, so use only scripts you trust. WOYM switches back to your normal user before it starts Python. Each run gets a `.woym/run-XXXX/` folder with the evidence and, once files are approved, `context/Dockerfile`. Keep these folders local, since paths and package names can be sensitive.

## Working with evidence.json

These commands read an `evidence.json` from `woym capture` and don't trace anything or need root. They only report what the evidence records.

`woym diff a.json b.json` lists packages (name and version), executables, project files and pip packages that were added or removed between two runs. With `--exit-code` it exits with status 1 when they differ.

`woym sbom evidence.json --format cyclonedx|spdx` prints a CycloneDX 1.5 or SPDX 2.3 JSON document. Debian packages become `pkg:deb/debian/NAME@VERSION` with their installed version. A pip package that capture flagged for review is listed as `pkg:pypi/NAME` with no version, because the evidence only has its import path, so NAME is the import name and may differ from the distribution name. Project files aren't listed.

`woym export evidence.json --format devcontainer|nix|apt` prints one of:

- `devcontainer`: a `devcontainer.json` that builds from the `Dockerfile` placed next to it. With `--base` it uses `debian:N-slim` and runs `apt-get install` in `postCreateCommand` instead.
- `nix`: a `shell.nix` with the packages WOYM could map to nixpkgs. Debian packages without a mapping are left as comments. Check the mapping before relying on it.
- `apt`: the sorted Debian package names, one per line, including `python3`.

## Build from source

You need Debian 13 on x86-64, a C toolchain, Rust stable with Clippy and rustfmt, Rust nightly with `rust-src`, and [bpf-linker](https://github.com/aya-rs/bpf-linker/releases) 0.13.0 on your PATH. For the demo, install `python3`, `figlet` and `sudo`, plus `python3-yaml` for the extra projects.

```sh
rustup toolchain install nightly --profile minimal --component rust-src
bash scripts/check.sh
python3 scripts/smoke.py target/debug/woym
python3 scripts/project_tests.py target/debug/woym
```

With Docker installed, add `--docker` to `smoke.py` to run the same image check that GitHub runs.

## Limits

- WOYM handles one short, trusted Python script in a fixed folder, with no extra arguments or interactive input. Capture runs real code with no sandbox.
- It only sees what one run did. Code paths that input didn't reach are missed, and an opened file isn't necessarily required.
- It only resolves Debian packages. pip installs, virtualenvs, data files outside your project, environment variables and services need manual review.
- Package versions go in the evidence but aren't pinned in the Dockerfile, so rebuilt images can differ.

## License

WOYM is [MIT](LICENSE). The eBPF program in `ebpf/`, which is loaded into the kernel, is available under MIT or [GPL-2.0](ebpf/LICENSE-GPL-2.0), at your option. It declares `Dual MIT/GPL` to the kernel.
