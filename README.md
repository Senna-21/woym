# WOYM · Works On Your Machine

**My Python script works here. What did I forget to install over there?**

[Five lines of Python](examples/report/report.py) read a message and print a banner. Every import comes with Python. Hide the external program that draws the letters, though, and the script fails with `FileNotFoundError: 'figlet'`.

WOYM watches one working run with Rust and eBPF, asks Debian who owns each helper and system Python module, and drafts a Dockerfile after you approve the files to copy.

```text
Executed  /usr/bin/figlet -> /usr/bin/figlet-figlet
Package   figlet (2.2.5-3+b2)
Approved  message.txt
Approved  report.py
```

The generated recipe includes this line.

```dockerfile
RUN apt-get update && apt-get install -y --no-install-recommends figlet python3 && rm -rf /var/lib/apt/lists/*
```

**Verified on Debian 13 under WSL 2 (kernel 6.18) and on GitHub’s runners (kernel 7.0).** The Python-only container failed on the missing `figlet` command. The image built from WOYM’s Dockerfile ran offline without host mounts and matched the original exit code (0) and all 180 bytes of output. This covers one command and one input.

[![Verify and build](https://github.com/Senna-21/woym/actions/workflows/verify.yml/badge.svg)](https://github.com/Senna-21/woym/actions/workflows/verify.yml)

The [Verify and build](.github/workflows/verify.yml) workflow repeats this check in public. It builds the archive on GitHub from the tagged source, records signed build provenance, and runs the demo against that exact archive in a privileged Debian 13 container on GitHub’s kernel. Its log shows every PASS line. The [first passing run](https://github.com/Senna-21/woym/actions/runs/50487074309) covered the four extra projects too. Each preview release built by the workflow links the run that produced it.

## Try the Linux preview

Download the archive and its checksum from the [Linux preview release](https://github.com/Senna-21/woym/releases/tag/v0.1.0-preview.1). It includes the executable with embedded eBPF, a demo and its test runner. Use Debian 13 x86-64 with `python3`, `figlet`, `sudo` and a kernel with eBPF tracing enabled. Review the code and verify the download before running a privileged tracer. For an archive built by the workflow, `gh attestation verify woym-linux-x86_64.tar.gz -R Senna-21/woym` also shows which run and commit produced it.

```sh
sha256sum -c woym-linux-x86_64.tar.gz.sha256
tar -xzf woym-linux-x86_64.tar.gz
cd woym-linux-x86_64
./woym --help
python3 scripts/smoke.py ./woym
```

To try your own trusted script, use the absolute path to the executable from the script's directory. Start with `sudo /path/to/woym capture -- python3 my_script.py`. The command runs your code. Check the list of files and approve each input as shown below.

## Build from source

Use a trusted checkout on Debian 13 x86-64. The kernel must allow privileged eBPF tracepoints, ring buffers and the PID namespace helper. The build needs a C toolchain, Rust stable with Clippy and rustfmt, nightly with Rust sources, and [bpf-linker](https://github.com/aya-rs/bpf-linker/releases) on PATH. Tested with bpf-linker 0.13.0. Install system Python, figlet and sudo for this example.

```sh
rustup toolchain install nightly --profile minimal --component rust-src
bash scripts/check.sh
python3 scripts/smoke.py target/debug/woym
# For the extra projects, install Debian's python3-yaml package first.
python3 scripts/project_tests.py target/debug/woym
```

To see the two steps separately, run these commands from the project root after building. Use an ordinary account with sudo. The tracer loads first, drops privileges, then starts Python. Both commands run the script. Review the file list before the second run.

```sh
cd examples/report
sudo ../../target/debug/woym capture -- python3 report.py
sudo ../../target/debug/woym capture --include report.py --include message.txt -- python3 report.py
```

Each run gets a fresh `.woym/run-XXXX/` folder. Read `evidence.json` for observed files, approvals, executable paths and package versions. A run with approvals also produces `context/Dockerfile` and the approved files. Keep these local. Paths, package names and approved input files may be sensitive.

## Check the generated image locally

With Docker available to your ordinary account, run `python3 scripts/smoke.py target/debug/woym --docker` from the repository root, or `python3 scripts/smoke.py ./woym --docker` from the unpacked preview. GitHub Actions is optional.

The test starts both images from the same Debian slim base. The first adds Python and the two demo files and must fail because `figlet` is missing. The second uses WOYM’s generated Dockerfile and must match the original exit status and every byte of stdout. Builds need network access. Both containers run offline without mounting host directories. This checks the recipe for one input on the current machine. Testing the tracer on a different kernel is a separate check.

## Scope

- One short, trusted system Python script in a fixed directory. Capture executes real code and provides no sandbox. Use a stable checkout without concurrent writers. The script gets a minimal environment, no interactive input and no extra arguments.
- Aya follows the launched process and its children. WOYM pairs calls with their results for `execve`, `open` and `openat`. It rejects incomplete records and unsupported directory changes. Observing a file open does not establish that the file is essential.
- Only plain, relative, explicitly approved project files are copied. Hidden paths and symlinks are refused. WOYM checks executables in system bin directories and module reads under `/usr/lib/python3/dist-packages`. For example, an observed PyYAML cache file can lead to the Debian package `python3-yaml`. Reads from pip, `~/.local` and virtual environment packages are listed as `Review` items with a warning, because they are not added to the Dockerfile. Outside data files, environment settings and services need manual review.
- One command and one input cover one path through a program. Package versions are recorded but installation is unpinned. Neither full coverage nor reproducible image bytes are guaranteed.

## License

WOYM is available under the [MIT License](LICENSE). The eBPF program in `ebpf/`, which the executable embeds and loads into the kernel, is available under either the MIT License or the [GNU GPL version 2](ebpf/LICENSE-GPL-2.0), at your option. It declares `Dual MIT/GPL` to the kernel.
