#!/bin/bash
set -euo pipefail

# Start the application in production mode with Docker Compose.
# Make sure to have the .env file configured with the correct environment variables.
if [ -z "${ZERF_GIT_COMMIT:-}" ] && git_commit="$(git rev-parse --verify HEAD 2>/dev/null)"; then
  export ZERF_GIT_COMMIT="$git_commit"
fi

# Version precedence: argument > .env > default (latest).
# dev → build from local Dockerfiles; anything else → use registry image.
if [ -n "${1:-}" ]; then
  export ZERF_VERSION="$1"
else
  ZERF_VERSION="$(grep -E '^ZERF_VERSION=' .env 2>/dev/null | cut -d= -f2 || true)"
  export ZERF_VERSION="${ZERF_VERSION:-latest}"
fi

# The app connects to the database with an account of its own (see the
# db-setup service in docker/docker-compose-local.yml). Installations set up
# before that account existed have no password for it yet: create one, once,
# and keep it in .env with the other secrets.
if [ -f .env ] && ! grep -Eq '^ZERF_APP_DB_PASSWORD=.+' .env; then
  if command -v openssl >/dev/null 2>&1; then
    app_db_password="$(openssl rand -hex 32)"
  else
    app_db_password="$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  fi
  if grep -Eq '^ZERF_APP_DB_PASSWORD=' .env; then
    sed -i "s|^ZERF_APP_DB_PASSWORD=.*$|ZERF_APP_DB_PASSWORD=$app_db_password|" .env
  else
    printf '\n# Password of the database account the app uses (created automatically).\nZERF_APP_DB_PASSWORD=%s\n' "$app_db_password" >>.env
  fi
  echo "Added a password for the app's database account to .env."
fi

if [ "$ZERF_VERSION" = "dev" ]; then
  docker compose -f docker/docker-compose-local.yml -f docker/docker-compose-public.yml --env-file .env up -d --build
else
  # --pull always: refresh the registry image even when a local copy is cached.
  # --no-build: do not fall back to building from local Dockerfiles.
  docker compose -f docker/docker-compose-local.yml -f docker/docker-compose-public.yml --env-file .env up -d --no-build --pull always
fi
