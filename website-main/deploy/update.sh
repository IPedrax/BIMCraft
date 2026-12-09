#!/usr/bin/env bash
# Pulls the newest website image and restarts the container only if there is one. Run from cron every few minutes:
#   */5 * * * * /opt/bimcraft-website/update.sh >> /var/log/bimcraft-website-update.log 2>&1
set -euo pipefail
cd "$(dirname "$0")"
exec 9>.update.lock
flock -n 9 || exit 0
docker compose pull --quiet
docker compose up -d --remove-orphans
docker image prune -f >/dev/null
