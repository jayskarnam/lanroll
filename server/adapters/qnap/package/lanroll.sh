#!/bin/sh
# QPKG service script. QTS runs it as admin, so it drops to the unprivileged
# `lanroll` account before starting the server; the server never runs as admin.
CONF_FILE=/etc/config/qpkg.conf
QPKG_ROOT=$(/sbin/getcfg Lanroll Install_Path -f "$CONF_FILE")
VOLUME=$(dirname "$QPKG_ROOT")          # e.g. /share/CACHEDEV1_DATA/.qpkg
VOLUME=$(dirname "$VOLUME")             # e.g. /share/CACHEDEV1_DATA
DATA="$VOLUME/.lanroll"                 # hidden folder: never a shared folder
CONF="$DATA/lanroll.toml"
STORE="$DATA/store"
PID="$DATA/lanroll.pid"
LOG="$DATA/lanroll.log"
BIN="$QPKG_ROOT/bin/lanroll-server"

ensure_account() {
    grep -q '^lanroll:' /etc/passwd && return 0
    /bin/adduser -S -D -H -h /nonexistent -s /bin/false lanroll
}

running() { [ -f "$PID" ] && kill -0 "$(cat "$PID")" 2>/dev/null; }

case "$1" in
    start)
        ENABLED=$(/sbin/getcfg Lanroll Enable -u -d FALSE -f "$CONF_FILE")
        [ "$ENABLED" = "TRUE" ] || exit 1
        running && exit 0
        ensure_account
        mkdir -p "$DATA"
        if [ ! -f "$CONF" ]; then
            sed "s#@STORE@#$STORE#" "$QPKG_ROOT/lanroll.toml.in" >"$CONF"
        fi
        chown lanroll "$DATA" "$CONF"
        chmod 0700 "$DATA"
        chmod 0600 "$CONF"
        su -s /bin/sh lanroll -c "'$BIN' init --config '$CONF'" >>"$LOG" 2>&1 || exit 1
        su -s /bin/sh lanroll -c "'$BIN' serve --config '$CONF' & echo \$! >'$PID'" >>"$LOG" 2>&1
        ;;
    stop)
        running && kill "$(cat "$PID")"
        rm -f "$PID"
        ;;
    restart)
        "$0" stop
        "$0" start
        ;;
    status)
        running && echo "running" || echo "stopped"
        ;;
    *)
        echo "Usage: $0 {start|stop|restart|status}"
        exit 1
        ;;
esac
exit 0
