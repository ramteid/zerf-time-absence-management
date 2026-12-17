#!/bin/bash
set -euo pipefail

# Start the application in production mode with Docker Compose.
# Make sure to have the .env file configured with the correct environment variables.
#
# The app is published on 0.0.0.0:3333, so it is reachable from any device
# on the same LAN at http://<this-host-ip>:3333. Origin enforcement is
# disabled in this mode so any LAN address works without extra configuration;
# CSRF tokens are still enforced. Use start_public.sh for HTTPS deployments
# with strict origin enforcement.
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

# DEBUG=true → debug build profile, unminified frontend, RUST_BACKTRACE=1.
debug="$(grep -E '^DEBUG=' .env 2>/dev/null | cut -d= -f2 || true)"
if [ "${debug:-false}" = "true" ]; then
  export ZERF_BUILD_PROFILE=debug
  export ZERF_FRONTEND_DEBUG_BUILD=true
  export RUST_BACKTRACE=1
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
  docker compose -f docker/docker-compose-local.yml --env-file .env up -d --build
else
  docker compose -f docker/docker-compose-local.yml --env-file .env up -d --no-build --pull always
fi

echo "App is running at http://localhost:3333 (also reachable from the LAN on port 3333)"
