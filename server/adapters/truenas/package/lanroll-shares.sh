#!/bin/sh
# Writes every SMB and NFS share on this TrueNAS to a JSON file the Lanroll app
# reads to make sure its store is not shared.
#
# It runs as root, so keep it, and the file it writes, in a folder that only
# root can write and that the app mounts read-only (/mnt/tank/apps/lanroll-shares).
# Never put it in the app's own dataset: the app can write there, and could
# then change what root runs or point the output at another file.
#
#   sudo mkdir -p /mnt/tank/apps/lanroll-shares
#   sudo cp lanroll-shares.sh /mnt/tank/apps/lanroll-shares/
#   sudo chown -R root:root /mnt/tank/apps/lanroll-shares
#   sudo chmod 0755 /mnt/tank/apps/lanroll-shares /mnt/tank/apps/lanroll-shares/lanroll-shares.sh
#
# Then add it as a TrueNAS Cron Job:
#   System > Advanced Settings > Cron Jobs > Add
#   Command:  /mnt/tank/apps/lanroll-shares/lanroll-shares.sh /mnt/tank/apps/lanroll-shares/shares.json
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
