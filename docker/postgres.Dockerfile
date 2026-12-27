# The Percona Distribution for PostgreSQL image is based on Red Hat UBI 9
# (not Debian).  Package manager is microdnf, the postgres user is uid 26,
# PGDATA defaults to /data/db, and the upstream entrypoint is /entrypoint.sh.
#
# Pinned to a specific digest to prevent pg_tde keyring format changes from
# silently breaking an existing encrypted data volume on the next rebuild.
# pg_tde stores its principal key in a format that is not guaranteed to be
# stable across Percona major releases.  An unplanned upgrade would make the
# live database unreadable until a dump-upgrade-restore cycle is performed.
#
# Currently pinned: Percona Distribution for PostgreSQL 18.7.1 (PostgreSQL
# 18.7, pg_tde 2.2.2).
#
# Two kinds of upgrade, and they are not handled the same way:
#
# * A minor release of the same major version that keeps the pg_tde version
#   (18.6 -> 18.7 was one) leaves the data files as they are. Take a backup,
#   update this digest, stop the old container (it shuts down cleanly, see
#   stop_signal in docker-compose-local.yml) and start the new image on the
#   same volumes. Going back to the previous digest works the same way.
#   Check the release notes first: they say when a minor release needs more
#   than new binaries.
#
# * A new major version, or a release that changes pg_tde, cannot read the
#   old data directory: (1) take a backup, (2) update this digest,
#   (3) rebuild, (4) wipe the postgres volumes, (5) start postgres (fresh
#   init), (6) restore from the backup with scripts/restore.sh.
FROM percona/percona-distribution-postgresql:18@sha256:9df9e96bac437b2964f77119aaa697fb4774de35c89d43b47f4933b83bd6fc4e

# We need root to install packages and copy our scripts into system paths.
# The base image switches to USER 26 (postgres) before its ENTRYPOINT;
# overriding it back to root means our entrypoint starts privileged, does
# its setup, then exec's into the upstream entrypoint, which itself drops
# privileges via gosu — the standard postgres-image pattern.
USER root

# openssl is required by our entrypoint and the keyring-encrypt init script
# to wrap/unwrap the pg_tde principal key.  The UBI minimal base does not
# ship the openssl CLI by default, so we add it explicitly.
RUN microdnf install -y openssl \
    && microdnf clean all

# Bake the pg_tde init scripts into the image so they run automatically on
# first-run initdb.  The official postgres entrypoint sorts init scripts
# lexicographically; 00-... runs before 99-...
COPY initdb/ /docker-entrypoint-initdb.d/

# Custom entrypoint wraps the upstream /entrypoint.sh: it decrypts the
# pg_tde keyring into an in-memory tmpfs before handing off.
COPY entrypoint-postgres.sh /usr/local/bin/entrypoint-postgres.sh

RUN chmod +x /usr/local/bin/entrypoint-postgres.sh \
              /docker-entrypoint-initdb.d/99-encrypt-keyring.sh

ENTRYPOINT ["/usr/local/bin/entrypoint-postgres.sh"]
CMD ["postgres"]
