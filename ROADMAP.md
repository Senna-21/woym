# Roadmap

This list shows what is planned, grouped by how soon it is expected to start. It can change.

## Now

- Demo recording: a short recording of the figlet demo in the README.
- Before-and-after example: the same script failing in a plain image and passing in the WOYM image.
- GitHub Action: captures a CI run and proposes a Dockerfile.
- `woym diff`: compares two captures and shows what changed.
- SBOM export: writes the captured packages as CycloneDX or SPDX.
- Other outputs: `devcontainer.json`, Nix, and apt package lists.

## Next

- Node and shell scripts.
- Ubuntu and Alpine.

## Later

- Quick ptrace mode for machines without eBPF.
- A crates.io release.

## Good first issues

These are small, self-contained tasks for a first contribution:

- Add a `--json` flag to `woym diff` for machine-readable output.
- Extend the Nix package mapping used by the Nix export.
- Print the evidence file path at the end of `woym capture`.
- Check the example commands in the README in CI.

## Proposing an item

To propose a roadmap item, open a [feature request](https://github.com/Senna-21/woym/issues/new/choose). Say what problem it solves, and check this list first.
