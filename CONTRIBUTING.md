# Contributing to WOYM

This file covers setup, checks, and the rules for changes. For how WOYM works, read [README.md](README.md).

## Setup

WOYM builds on Debian 13 on x86-64. You need:

- A C toolchain and a kernel with eBPF tracing.
- Rust stable with Clippy and rustfmt.
- Rust nightly with `rust-src`. The eBPF program builds with `-Z build-std=core`.
- [bpf-linker](https://github.com/aya-rs/bpf-linker/releases) 0.13.0 on your PATH.

```sh
rustup toolchain install nightly --profile minimal --component rust-src
rustup component add clippy rustfmt
```

`scripts/build.sh` uses the `nightly` toolchain. Set `WOYM_NIGHTLY` to use a dated nightly, as the CI workflow does.

For the live tests, install `python3`, `figlet` and `sudo`. Add `python3-yaml` for the extra projects. The live tests also need `jq`, `gzip` and `coreutils`, and Docker's `docker-cli` for `--docker`. `unseen.py` expects `humanize` in `/usr/local`, so install it with `pip install --break-system-packages humanize`.

## Checks

Run the checks before you open a pull request:

```sh
bash scripts/check.sh
```

The script checks formatting for both crates, builds the eBPF program, checks its `license` section, runs Clippy with warnings as errors, runs `cargo test --locked`, and prints the `woym --help` output. It does not need root.

## Live tests

The live tests trace real runs, so they need `sudo`. Run them as your normal user. The scripts call `sudo` themselves. Build the debug binary first with `cargo build`, then run:

```sh
python3 scripts/smoke.py target/debug/woym
python3 scripts/project_tests.py target/debug/woym
python3 -I scripts/unseen.py target/debug/woym
```

Add `--docker` to `smoke.py` or `unseen.py` to also build the generated image with Docker. The `--docker` option needs a normal user, not root.

If you could not run a live test, say so in the pull request and give the reason.

## Trusted code only

`woym capture` runs the script you pass to it, as root for the tracer and as your user for Python. It has no sandbox. Run it only on code you trust, and read the code before you run it. The live tests run only the scripts in this repository.

## Security issues

Do not open a public issue for a security problem. Report it privately with GitHub's "Report a vulnerability" form:

https://github.com/Senna-21/woym/security/advisories/new

[SECURITY.md](SECURITY.md) has the details.

## Commits and pull requests

Write a short imperative subject line for each commit, such as `Trim the README tagline`. Keep the body short and explain the reason for the change when it is not obvious.

A pull request must keep `scripts/check.sh` passing. Fill in the pull request template. If your change alters behaviour, update [README.md](README.md) in the same pull request.

## Licensing

Contributions are licensed under the [MIT License](LICENSE). Changes under `ebpf/` are licensed under MIT OR GPL-2.0-only, as set in `ebpf/Cargo.toml`. The GPL text is in [ebpf/LICENSE-GPL-2.0](ebpf/LICENSE-GPL-2.0). The eBPF object must keep the `Dual MIT/GPL` license section, which `scripts/bpf_license.py` checks.

## Roadmap

To propose a roadmap item, open a feature request. See [ROADMAP.md](ROADMAP.md) for the current list.
