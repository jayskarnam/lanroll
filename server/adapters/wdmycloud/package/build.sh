#!/bin/sh
# Builds MyCloudEX2Ultra_lanroll_<version>.bin on an x86_64 Linux computer (needs libxml2).
#   ./build.sh <path-to-lanroll-server> <version> <path-to-mksapkg-OS5> [model]
# mksapkg-OS5 is the packing tool for My Cloud apps: https://github.com/WDCommunity/wdpksrc
set -eu
BIN=$1
VERSION=$2
TOOL=$(readlink -f "$3")
MODEL=${4:-MyCloudEX2Ultra}
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=$(mktemp -d) # kept, so you can inspect what was packed

cp -r "$HERE/lanroll" "$WORK/lanroll" # the folder's name must match "Package:"
mkdir -p "$WORK/lanroll/bin"
install -m 0755 "$BIN" "$WORK/lanroll/bin/lanroll-server"
sed "s/@VERSION@/$VERSION/" "$WORK/lanroll/apkg.rc.in" >"$WORK/lanroll/apkg.rc"
chmod 0755 "$WORK"/lanroll/*.sh

# The tool signs with an old cipher that OpenSSL 3 only offers in its legacy provider.
cat >"$WORK/openssl.cnf" <<EOF
openssl_conf = init
[init]
providers = list
[list]
default = on
legacy = on
[on]
activate = 1
EOF
(cd "$WORK/lanroll" && OPENSSL_CONF="$WORK/openssl.cnf" "$TOOL" -E -s -m "$MODEL") >"$WORK/log" 2>&1 || {
    cat "$WORK/log" >&2
    exit 1
}
[ -s "$WORK/lanroll/apkg.sign" ] || { cat "$WORK/log" >&2; echo "the package wasn't signed" >&2; exit 1; }
set -- "$WORK/$MODEL"_lanroll_*.bin*
[ -s "$1" ] || { cat "$WORK/log" >&2; echo "no package was made" >&2; exit 1; }
mv "$1" "${MODEL}_lanroll_$VERSION.bin"
echo "built ${MODEL}_lanroll_$VERSION.bin"
