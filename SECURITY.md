# Security Policy

## Supported Versions

Only the latest release receives security fixes.

| Version | Supported |
| ------- | --------- |
| 0.1.x   | Yes       |

## Reporting a Vulnerability

Please do **not** report security vulnerabilities through public GitHub issues or pull requests.

Instead, report them privately via this repository's **Security** tab (**Report a vulnerability** / GitHub Private Vulnerability Reporting). If you can, include:

- The Jekt version (or commit hash), OS, and relevant tool versions (`rustc`, `ninja`, `pkgconf`, compiler, Qt).
- Minimal steps or a sample `Jekt.toml` / `.pc` input to reproduce the issue.
- The security impact you observed.

This is a single-maintainer project, so responses are best-effort rather than under a formal SLA.

## Scope

Jekt is a local build generator and CLI tool that invokes external executables (`ninja`, `pkgconf`, C/C++ compilers, archivers, and Qt tools such as `moc`, `uic`, and `rcc`).

- **In scope:** unintended command or shell-argument injection (e.g., via `Jekt.toml` fields, filenames, or `.pc` flags), path traversal or unsafe deletion/overwriting in `install`, `uninstall`, or `clean`, and symlink handling bugs.
- **Out of scope:** vulnerabilities in upstream tools (`ninja`, `pkgconf`, compilers, Qt), or arbitrary code execution from building untrusted C/C++ source code you explicitly choose to compile.

Please review third-party `Jekt.toml` files and dependencies before running `jekt generate`, `build`, `test`, or `install`.
