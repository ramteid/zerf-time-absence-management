#!/bin/bash
# Check which TLS key exchange groups a server accepts.
#
# Usage: scripts/check-tls-groups.sh <domain> [port]
#
# Needs OpenSSL 3.5 or newer on the machine running the check (older versions
# do not know the post-quantum hybrids). Expected result for Zerf: the two
# hybrids and P-384 are negotiated, X25519 and P-256 are refused with
# "alert number 40".
set -uo pipefail

domain="${1:?usage: $0 <domain> [port]}"
port="${2:-443}"

if ! openssl s_client -help 2>&1 | grep -q -- '-groups'; then
  echo "This OpenSSL cannot select key exchange groups; use OpenSSL 3.5 or newer." >&2
  exit 2
fi

for group in X25519MLKEM768 SecP384r1MLKEM1024 P-384 X25519 P-256; do
  echo "== ${group}"
  # s_client reports an accepted post-quantum hybrid as "Negotiated TLS1.3 group",
  # a classical curve as "Peer Temp Key" and a refused group as an alert.
  openssl s_client -connect "${domain}:${port}" -servername "${domain}" -groups "${group}" </dev/null 2>&1 \
    | grep -Ei 'Negotiated TLS1\.3 group: [^<]|Peer Temp Key|alert number'
done
