# Zerf Time & Absence Management

[![CI](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/ci.yml/badge.svg)](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/ci.yml)
[![Security Audit](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/audit.yml/badge.svg)](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/audit.yml)
[![Build & Push Image](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/build-push-image.yml/badge.svg)](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/build-push-image.yml)
[![Nager.Date Contract](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/nager-contract.yml/badge.svg)](https://github.com/ramteid/zerf-time-absence-management/actions/workflows/nager-contract.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Backend: Rust](https://img.shields.io/badge/backend-Rust-orange.svg)](https://www.rust-lang.org)
[![Frontend: Svelte](https://img.shields.io/badge/frontend-Svelte-FF3E00.svg)](https://svelte.dev)
[![Database: PostgreSQL](https://img.shields.io/badge/database-PostgreSQL-336791.svg)](https://www.postgresql.org)
[![Deploy: Docker](https://img.shields.io/badge/deploy-Docker-2496ED.svg)](https://www.docker.com)
[![Self-hosted](https://img.shields.io/badge/self--hosted-yes-success.svg)](#quick-setup)

Self-hosted time tracking and absence management for small teams. Covers working hours, leave requests, approvals, and monthly reports. Data stays on your own infrastructure.

`Zerf` is derived from the German word *Zeiterfassung* — time tracking.

<p align="center">
  <img src="docs/screenshots/tour.gif" alt="Animated tour of Zerf: dashboard, time entry, absences, team calendar, and reports" width="320">
</p>

## 🗂️ Overview

Four roles: employees log hours and request leave, assistants record time without a fixed weekly target or flextime account, team leads approve time sheets and absences, admins manage users, categories, holidays, and settings. Every change is recorded in an audit log.

Works on desktop and mobile.

## ✨ Key features

- ⏱️ **Time tracking** — category-based daily entries, weekly submission, overtime visibility, and week-reopen requests for corrections after submission
- 🏖️ **Absence management** — vacation, sick leave, training, special leave, unpaid leave, and more, each with a request/approve/reject workflow
- ✅ **Approval dashboard** — submitted weeks, absence requests, and reopen requests in one view
- 📅 **Team calendar** — absence overview with public holiday context
- 📊 **Reports & CSV export** — monthly per-employee breakdowns, team-level summaries, CSV for downstream processing
- 🔔 **Notifications** — in-app and optional email; automated reminders when employees have unsubmitted months past a configured deadline
- 🔐 **Encryption** — database and backups encrypted at rest; one key covers both
- 🌍 **English & German**

## 🔒 Security

- Passwords are hashed with Argon2id; accounts lock after repeated failed attempts
- Sessions use cryptographically random tokens with idle and absolute timeouts
- The database and all backups are encrypted at rest with a single key you control
- Every change is recorded in an audit log
- The database is not reachable from outside the Docker network

See [SECURITY.md](SECURITY.md) for technical details.

## User documentation

Detailed usage guidance and workflow logic are documented in [docs/user-guide.md](docs/user-guide.md).

If you are new to Zerf, start there for:

- first-login and first-week onboarding,
- role-based workflows,
- status and approval logic,
- flextime and leave-account behavior,
- practical answers for common edge cases.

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

### Demo data (optional)

Seeds a fresh (never-bootstrapped) database with realistic users, time entries, absences, and reopen-requests across all statuses — useful for evaluations and screencasts.

```bash
sudo apt install -y python3-psycopg2 python3-dotenv python3-argon2
python3 scripts/seed_test_data.py --yes
```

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
