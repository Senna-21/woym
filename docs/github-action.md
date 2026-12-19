# GitHub Action

The action traces one run of a Python script on a GitHub-hosted runner and writes the evidence and a build context (a Dockerfile plus the files you approved). It can open a pull request that adds that context to your repository.

It downloads a WOYM release, checks the SHA-256 and the build attestation, and runs `woym capture` as root inside a privileged `debian:13` container. Your script runs there, with no sandbox. Use it only on scripts you trust.

## Usage

```yaml
permissions:
  contents: read

steps:
  - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
    with:
      persist-credentials: false
  - id: woym
    uses: Senna-21/woym@main
    with:
      script: tools/report.py
      include: |
        report.py
        message.txt
      packages: figlet
```

A complete workflow that opens a pull request is in [examples/workflows/woym-capture.yml](../examples/workflows/woym-capture.yml). The job needs `actions/checkout` first, since the script is read from the workspace.

## Inputs

| Input | Default | Meaning |
| --- | --- | --- |
| `script` | required | Path of the Python script from the repository root. Must end in `.py`. |
| `include` | empty | Files to approve, one per line, relative to the script's folder. Without any, WOYM lists what it saw and writes no Dockerfile. |
| `packages` | empty | Extra apt packages to install in the capture container, separated by spaces. Needed when the script runs a tool such as `figlet`. |
| `version` | `v0.1.0-preview.2` | WOYM release tag to download. |
| `open-pr` | `false` | Open a pull request that adds the build context. |
| `output-dir` | `<script folder>/woym-image` | Folder the pull request adds, relative to the repository root. |
| `token` | `github.token` | Token for the release download and the pull request. |

Paths are checked before use: plain characters only, relative, no `..`, and the script must not be a symlink.

## Outputs

| Output | Meaning |
| --- | --- |
| `dockerfile` | Path of the generated Dockerfile in the run folder. Empty when no files were approved. |
| `context` | Path of the build context folder next to it. |
| `evidence` | Path of `evidence.json`. |
| `review` | Number of items WOYM flagged for manual review (pip packages, virtualenvs and similar). |
| `pr-url` | URL of the pull request. Empty when none was opened. |

The paths point into `<script folder>/.woym/run-XXXX/`. They exist only for the rest of the job, so upload them as an artifact if later jobs need them. The job summary lists the packages found, the review items and the Dockerfile.

## Dockerfile paths and the pull request

The Dockerfile's `COPY` lines are relative to `context/`, which holds the approved files. Copying the Dockerfile alone would break the build. The pull request therefore adds the whole context folder (the Dockerfile and the approved files) to `output-dir`, and the image builds from there:

```sh
docker build woym-image/
```

The approved files are copies of files already in your repository, so the pull request duplicates them. Delete the folder when you no longer need it.

## Permissions for the pull request

- The workflow or job needs `contents: write` and `pull-requests: write`.
- In the repository settings under Actions, "Allow GitHub Actions to create and approve pull requests" must be on.
- The branch is named `woym/context-<run id>-<attempt>`, one per run. The action never pushes to the default branch.
- When the folder already matches what the run produced, no branch or pull request is made and the step succeeds.
- Pull requests created with `GITHUB_TOKEN` do not start other workflows. Use a personal or app token in `token` if the pull request needs checks.
- Pull requests from forks get a read-only token, so `open-pr` fails there.

Without `open-pr` the action needs only `contents: read`.

## Privileged and eBPF requirements

- A GitHub-hosted `ubuntu-24.04` (x86-64) runner with Docker and passwordless `sudo`. Self-hosted runners work if they meet the same conditions.
- The runner kernel must allow tracepoint tracing. The action mounts tracefs on the host if needed and starts the container with `--privileged`.
- The capture runs as a regular user inside the container and calls `sudo woym`, as WOYM requires. Files it creates in your workspace are handed back to the runner user, so later steps can read and delete them.
- Capture is not a sandbox. Run it on trusted code in trusted workflows, never on pull requests from forks.

## Supply chain

`fetch.sh` downloads the release archive and checksum with `gh`, runs `sha256sum -c`, then `gh attestation verify` against `Senna-21/woym` and the `verify.yml` signing workflow. The run stops if either check fails. Pin `uses:` to a commit SHA.

## Limits

- One Python script in a fixed folder, no arguments, no input.
- Debian 13 on x86-64 only. Only Debian packages are resolved; pip installs, virtualenvs, environment variables and services need manual review.
- Package versions are not pinned in the Dockerfile.
- The capture container installs `python3` and your `packages`. A script that needs more at capture time will fail or be flagged.
- If the capture step fails, the summary and outputs are not written; read the step log.
- The evidence contains paths and package names. Do not publish it from private repositories without a look.

## Testing the action

The [action-test](../.github/workflows/action-test.yml) workflow runs the action on `examples/report`. It is manual (`workflow_dispatch`) only.
