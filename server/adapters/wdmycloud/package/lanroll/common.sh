#!/bin/sh
# Shared by the app's scripts. My Cloud runs them as root with BusyBox's shell, so
# the server is started with --run-as and drops to an unprivileged id by itself.
DATA=${LANROLL_DATA:-/mnt/HD/HD_a2/.lanroll} # hidden folder: never a share
CONF=$DATA/lanroll.toml
LOG=$DATA/lanroll.log
PID=${LANROLL_PID:-/var/run/lanroll.pid}
WEB=${LANROLL_WEB:-/var/www/apps/lanroll}
# A number, not a name: My Cloud rebuilds /etc/passwd at every boot.
ID=10001

running() {
    [ -f "$PID" ] && grep -q lanroll-server "/proc/$(cat "$PID")/cmdline" 2>/dev/null
}

# "address/prefix" of the network interface that has the default route.
lan_address() {
    dev=$(ip -4 route show 2>/dev/null | sed -n 's/^default .*dev \([^ ]*\).*/\1/p' | head -n 1)
    [ -n "$dev" ] && ip -4 addr show dev "$dev" 2>/dev/null | sed -n 's/^ *inet \([0-9./]*\).*/\1/p' | head -n 1
}

private_data() {
    mkdir -p "$DATA"
    chown $ID:$ID "$DATA"
    chmod 0700 "$DATA"
}
