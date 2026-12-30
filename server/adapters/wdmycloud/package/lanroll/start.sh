#!/bin/sh
HERE=$(readlink -f "${1:-$(dirname "$0")}")
. "$HERE/common.sh"
running && exit 0
[ -f "$CONF" ] || { echo "Lanroll isn't set up yet. Over SSH, run: sh $HERE/setup.sh"; exit 0; }
private_data
umask 077
[ -f "$LOG" ] && mv -f "$LOG" "$LOG.old"
: >"$LOG"
chown $ID:$ID "$LOG" "$CONF"
chmod 0600 "$CONF"
# `start` sets up the store, key and database if needed, runs every check, then serves.
"$HERE/bin/lanroll-server" start --run-as "$ID" --config "$CONF" </dev/null >>"$LOG" 2>&1 &
echo $! >"$PID"
