# Security

Smart Routing changes how a computer sends its internet traffic, and part of it runs with full permission. Security reports are welcome and taken seriously.

## Reporting a problem

Please do not open a public issue for a security problem.

Use GitHub's private reporting: <https://github.com/UmarSidiki/smart-routing/security/advisories/new> (or **Security, then Report a vulnerability** on the repository page). If that does not work for you, open an issue that says only "I have a security report" and ask for a private way to send it. Leave out details until a private channel exists.

Helpful to include: what you found, the steps to see it, the version (`smart-routing --version`), and your distribution.

We aim to answer within 7 days and to fix confirmed problems in the next release.

## What is covered

The design rules, and what protects what, are in [docs/security.md](docs/security.md). In short:

- Commands that run with full permission use a protected, root-owned copy of the program, through one fixed helper and a polkit policy. They never run code from a folder the user can edit.
- Files in a user's home folder are read as checked data. They are never run as code, and root never writes to them.
- The background service is sandboxed by systemd.
- No passwords are stored. Privileged work goes through `pkexec`.

Reports about any of these rules being broken are in scope.

## Supported versions

Only the latest release gets security fixes.
