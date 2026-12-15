#!/bin/sh
# Writes every SMB and NFS share on this TrueNAS to a JSON file the Lanroll app
# reads to make sure its store is not shared. Add it as a TrueNAS Cron Job:
#   System > Advanced Settings > Cron Jobs > Add
#   Command:  /mnt/tank/apps/lanroll/lanroll-shares.sh /mnt/tank/apps/lanroll/shares.json
#   Run As User: root     Schedule: every 5 minutes (*/5 * * * *)
# Lanroll refuses to start if this file is missing or older than 15 minutes.
set -eu
OUT="$1"
TMP="$OUT.tmp"
NOW=$(date +%s)
SMB=$(midclt call sharing.smb.query)
NFS=$(midclt call sharing.nfs.query)
printf '{"generated_at":%s,"smb":%s,"nfs":%s}\n' "$NOW" "$SMB" "$NFS" >"$TMP"
chmod 0644 "$TMP"
mv "$TMP" "$OUT"
