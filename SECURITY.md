# Security

Smart Routing changes how a computer sends its internet traffic, and the Linux background service runs with full permission. Security reports are welcome and taken seriously.

## Reporting a problem

Please do not open a public issue for a security problem.

Use GitHub's private reporting: <https://github.com/UmarSidiki/smart-routing/security/advisories/new> (or **Security, then Report a vulnerability** on the repository page). If that does not work for you, open an issue that says only "I have a security report" and ask for a private way to send it. Leave out details until a private channel exists.

Helpful to include: what you found, the steps to see it, the version (`sr --version` or the Settings page), and your operating system.

We aim to answer within 7 days and to fix confirmed problems in the next release.

## What is covered

The design rules are in [docs/security.md](docs/security.md). In short:

- Only `sr daemon`, `sr apply`, `sr install` and `sr uninstall` need root. The window, proxy and downloader run as the user.
- Settings are read as checked TOML data. They are never run as code.
- `unsafe` code is forbidden across the workspace.
- No passwords are stored by the app. Proxy logins live in your own config file; keep it readable only by you.
- The support report masks IPv4, IPv6 and MAC addresses.

Reports about any of these rules being broken are in scope.

## Supported versions

Only the latest release gets security fixes. The Python version on the `legacy` branch is no longer maintained.
