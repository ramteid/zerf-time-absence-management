#!/bin/bash
set -euo pipefail

# One-step setup for Zerf.
#
#   ./setup.sh                          local stack (http://localhost:3333)
#   ./setup.sh --domain zerf.example.com  public stack (Caddy, HTTPS)
#   ./setup.sh --version v1.2.0         pin a release (default: latest)
#
# What it does:
#   1. Creates .env from .env.example with fresh random secrets.
#   2. Creates and starts the Docker Compose services (via start_local.sh or
#      start_public.sh, the same scripts used for later restarts).
#
# It never touches an existing installation: if .env exists, it stops
# immediately and changes nothing. The same applies if Zerf's data volumes
# already exist without a .env, because a new encryption key could not open them.

cd "$(dirname "$0")"

domain=""
version=""
while [ $# -gt 0 ]; do
  case "$1" in
    --domain|--version)
      if [ $# -lt 2 ]; then echo "$1 needs a value (try --help)" >&2; exit 1; fi
      if [ "$1" = "--domain" ]; then domain="$2"; else version="$2"; fi
      shift 2 ;;
    -h|--help) sed -n '3,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $1 (try --help)" >&2; exit 1 ;;
  esac
done

# --- Existing installation: do nothing ---------------------------------------
if [ -e .env ] || [ -L .env ]; then
  echo ".env already exists, so nothing was changed or started."
  echo "To start or restart the stack, run ./start_local.sh or ./start_public.sh."
  exit 0
fi

# --- Check inputs and prerequisites ------------------------------------------
if [ -n "$domain" ] && ! [[ "$domain" =~ ^([A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?\.)+[A-Za-z]{2,}$ ]]; then
  echo "Invalid domain: '$domain'. Use a hostname such as zerf.example.com (no https://, no path)." >&2
  exit 1
fi
if [ -n "$version" ] && ! [[ "$version" =~ ^[A-Za-z0-9._-]+$ ]]; then
  echo "Invalid version: '$version'. Use latest, dev or a release such as v1.2.0." >&2
  exit 1
fi

if ! command -v docker >/dev/null 2>&1; then
  echo "Docker is required but not installed. See https://docs.docker.com/engine/install/" >&2
  exit 1
fi
if ! docker compose version >/dev/null 2>&1; then
  echo "Docker Compose v2 is required (the 'docker compose' command)." >&2
  exit 1
fi
if ! docker info >/dev/null 2>&1; then
  echo "Cannot talk to the Docker daemon. Is it running, and may your user use it?" >&2
  exit 1
fi
# The public overlay uses '!reset', which needs Compose 2.24 or newer.
if [ -n "$domain" ]; then
  compose_version="$(docker compose version --short 2>/dev/null || echo 0)"
  compose_version="${compose_version#v}"
  if [ "$(printf '%s\n2.24.0\n' "$compose_version" | sort -V | head -n1)" != "2.24.0" ]; then
    echo "Public setup needs Docker Compose 2.24 or newer (found $compose_version)." >&2
    exit 1
  fi
fi

# Data volumes from an earlier installation are encrypted with that
# installation's key. A new key would lock them for good, so stop here.
for volume in zerf_postgres_data zerf_postgres_db_data; do
  if docker volume inspect "$volume" >/dev/null 2>&1; then
    echo "Docker volume '$volume' already exists but there is no .env." >&2
    echo "A new encryption key could not open that data. Restore your old .env instead," >&2
    echo "or remove the old volumes first if you really want to start from scratch." >&2
    exit 1
  fi
done

# --- Create .env --------------------------------------------------------------
random_hex() {
  if command -v openssl >/dev/null 2>&1; then
    openssl rand -hex 32
  else
    head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n'
  fi
}

# Build the file under a temporary name and move it into place only when it is
# complete. A failure half-way must not leave a broken .env behind, because a
# rerun would then see it and (by design) do nothing.
# mktemp creates the file readable by its owner only, so the secrets are never
# exposed, and the umask of the start scripts below stays untouched.
env_tmp="$(mktemp .env.setup.XXXXXX)"
trap 'rm -f "$env_tmp"' EXIT
cp .env.example "$env_tmp"

# Replace the value of KEY= in the new file. Values are hex or validated, so '|' is safe.
set_env_value() {
  sed -i "s|^$1=.*$|$1=$2|" "$env_tmp"
}

set_env_value ZERF_POSTGRES_PASSWORD "$(random_hex)"
set_env_value ZERF_APP_DB_PASSWORD "$(random_hex)"
set_env_value ZERF_DB_ENCRYPTION_KEY "$(random_hex)"
set_env_value ZERF_POSTGRES_USER zerf
set_env_value ZERF_POSTGRES_DB zerf
[ -z "$version" ] || set_env_value ZERF_VERSION "$version"
[ -z "$domain" ] || set_env_value ZERF_DOMAIN "$domain"

# Every required value must be set now, otherwise compose would fail later.
required_keys="ZERF_POSTGRES_PASSWORD ZERF_APP_DB_PASSWORD ZERF_DB_ENCRYPTION_KEY ZERF_POSTGRES_USER ZERF_POSTGRES_DB"
[ -z "$domain" ] || required_keys="$required_keys ZERF_DOMAIN"
for key in $required_keys; do
  if ! grep -Eq "^$key=.+" "$env_tmp"; then
    echo "Could not set $key: is it missing from .env.example?" >&2
    exit 1
  fi
done

chmod 600 "$env_tmp"
mv "$env_tmp" .env
echo "Created .env with new random secrets."

# --- Create and start the services -------------------------------------------
if [ -n "$domain" ]; then
  ./start_public.sh
  app_url="https://$domain"
else
  ./start_local.sh
  app_url="http://localhost:3333"
fi

# Wait until the app reports healthy (the database starts first, which can take a while).
echo "Waiting for the app to become ready..."
status="starting"
for _ in $(seq 1 60); do
  status="$(docker inspect -f '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' zerf-app 2>/dev/null || echo starting)"
  [ "$status" = "healthy" ] && break
  sleep 3
done

if [ "$status" != "healthy" ]; then
  echo "The app is not healthy yet (status: $status). Check: docker logs zerf-app" >&2
  exit 1
fi

cat <<EOF

Zerf is running at $app_url
Open it in your browser to create the first administrator account.

IMPORTANT: back up your .env file (password manager or secrets vault).
ZERF_DB_ENCRYPTION_KEY in it protects the database and all backups.
If you lose it, that data cannot be recovered.
EOF
