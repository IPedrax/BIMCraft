#!/usr/bin/env bash
# Pulls the newest website image and restarts the container only if there is one. Run as root from /etc/cron.d every five minutes:
#   */5 * * * * root /opt/bimcraft-website/update.sh >> /var/log/bimcraft-website-update.log 2>&1
set -euo pipefail
cd "$(dirname "$0")"
exec 9>.update.lock
flock -n 9 || exit 0
before="$(docker inspect --format '{{.Image}}' bimcraft-website 2>/dev/null || true)"
docker compose pull --quiet
docker compose up -d --remove-orphans
after="$(docker inspect --format '{{.Image}}' bimcraft-website 2>/dev/null || true)"
[ "$before" = "$after" ] || echo "$(date -u +%FT%TZ) updated: ${before:0:19} -> ${after:0:19}"
docker image prune -f >/dev/null
