#!/bin/sh
# First-time setup, or changing the admin password. Run over SSH: sh setup.sh
set -eu
HERE=$(dirname "$(readlink -f "$0")")
. "$HERE/common.sh"

net=$(lan_address) || net=
[ -n "$net" ] || { echo "Couldn't find this NAS's network address." >&2; exit 1; }
ip=${net%/*}
echo "This NAS: $ip   Home network: $net"

ask() {
    printf '%s' "$1" >&2
    stty -echo 2>/dev/null || :
    read -r answer
    stty echo 2>/dev/null || :
    echo >&2
}
trap 'stty echo 2>/dev/null || :' EXIT
trap 'exit 1' INT TERM
ask "Choose a password for Lanroll's admin page (12 characters or more, not shown): "
first=$answer
ask "Type it again: "
[ "$first" = "$answer" ] || { echo "They don't match. Nothing was changed." >&2; exit 1; }
hash=$(printf '%s\n' "$first" | "$HERE/bin/lanroll-server" hash-password) || exit 1
unset first answer

private_data
umask 077
# '|' never appears in a password hash or an address.
sed -e "s|@NAS_IP@|$ip|" -e "s|^lan_subnets = .*|lan_subnets = [\"$net\"]|" -e "s|@HASH@|$hash|" \
    "$HERE/lanroll.toml.in" >"$CONF.new"
mv -f "$CONF.new" "$CONF"

sh "$HERE/stop.sh" "$HERE"
sh "$HERE/start.sh" "$HERE"
i=0
while [ $i -lt 30 ] && ! grep -q listening "$LOG"; do
    sleep 1
    running || break
    i=$((i + 1))
done
if grep -q listening "$LOG"; then
    echo
    echo "Lanroll is running. Write down this fingerprint; your phone shows it when you pair:"
    grep "NAS key fingerprint" "$LOG"
    echo "Admin page: https://$ip:8444/admin   (name: admin)"
else
    echo "Lanroll didn't start:" >&2
    tail -n 10 "$LOG" >&2
    exit 1
fi
