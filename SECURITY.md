# Security Policy

## Supported versions

Only the latest preview release is supported.

## Reporting a vulnerability

Report security problems privately. Do not open a public issue or pull request for them.

Use GitHub's private advisory form:

https://github.com/Senna-21/woym/security/advisories/new

Include the WOYM version or commit, the steps to reproduce, and what an attacker could do with the problem.

WOYM loads its eBPF program as root, and it runs the script you trace. Reports about privilege handling are especially welcome. That includes the eBPF loader, the step that switches to your normal user before Python starts, and the code that copies approved files into the build.
