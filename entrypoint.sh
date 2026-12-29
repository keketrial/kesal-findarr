#!/bin/sh
# PUID / PGID : l'appli tourne avec ce compte de la machine, et les fichiers rangés lui appartiennent (comme les images linuxserver.io).
# Absents ou 0 : root, comme avant la 2.4. UMASK : droits des fichiers créés (022 par défaut).
set -e
umask "${UMASK:-022}"
if [ "$(id -u)" = 0 ] && [ "${PUID:-0}" != 0 ]; then
  gid="${PGID:-$PUID}"
  mkdir -p /data
  # seulement ce qui n'est pas déjà à lui : rapide aux démarrages suivants
  find /data \( ! -user "$PUID" -o ! -group "$gid" \) -exec chown -h "$PUID:$gid" {} +
  exec su-exec "$PUID:$gid" "$@"
fi
exec "$@"
