# Zerf Time & Absence Management

[![CI](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/ci.yml/badge.svg)](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Self-hosted time tracking and absence management for small teams: working hours, leave requests, approvals and monthly reports. Your data stays on your own server.

`Zerf` is short for the German *Zeiterfassung* (time tracking).

## Quick setup

**You need:** a Linux host with [Docker](https://docs.docker.com/engine/install/) and Docker Compose.

```bash
git clone https://github.com/ramteid/zerf-time-absence-management.git
cd zerf-time-absence-management
./setup.sh
```

That is the whole setup. The script creates a `.env` file with fresh random secrets, then creates and starts all services. When it finishes, open **http://localhost:3333** and create the first administrator account.

### Public deployment (HTTPS)

Point your domain at the host, make ports 80 and 443 reachable, then run:

```bash
./setup.sh --domain zerf.example.com
```

Caddy gets the TLS certificate automatically. This needs Docker Compose 2.24 or newer.

### Options

| Option | Effect |
| --- | --- |
| `--domain <host>` | Public deployment with HTTPS instead of the local stack |
| `--version <tag>` | Release to run, e.g. `v1.2.0`. Default: `latest` |

### Good to know

- **Back up your `.env` file** (password manager or secrets vault). It holds `ZERF_DB_ENCRYPTION_KEY`, which protects the database and all backups. Without it, that data cannot be recovered.
- `setup.sh` never touches an existing installation. If `.env` already exists, it stops and changes nothing.
- The local stack has no HTTPS. Use it on a trusted network only, never on the internet.

## Daily use

| Task | Command |
| --- | --- |
| Start or restart the local stack | `./start_local.sh` |
| Start or restart the public stack | `./start_public.sh` |
| Update to a newer release | `./start_local.sh v1.3.0` (or `./start_public.sh v1.3.0`) |
| Restore a backup | `./scripts/restore.sh` |
| Stop the stack | `docker compose -f docker/docker-compose-local.yml down` |

Releases are listed on the [GitHub Releases page](https://github.com/ramteid/zerf-time-absence-management/releases). Pending database migrations run automatically on start.

Backups run automatically and are encrypted. Configure uploads to Nextcloud in the admin settings.

## More

- [User guide](docs/user-guide.md): roles, workflows, approvals, flextime and leave
- [Security](SECURITY.md): how Zerf protects your data
- [License](LICENSE): MIT
