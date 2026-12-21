#!/bin/sh
# Builds lanroll-<version>-<arch>.spk from a cross-compiled lanroll-server binary.
#   ./build.sh <path-to-lanroll-server> <version> <dsm-arch, e.g. x86_64 or armv8>
# The binary must be built for the NAS's CPU, e.g.
#   cargo build --release -p lanroll-server --target x86_64-unknown-linux-musl
set -eu
BIN="$1"; VERSION="$2"; ARCH="$3"
HERE="$(cd "$(dirname "$0")" && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

mkdir -p "$WORK/pkg/bin" "$WORK/pkg/share" "$WORK/spk"
install -m 0755 "$BIN" "$WORK/pkg/bin/lanroll-server"
install -m 0644 "$HERE/lanroll.toml.in" "$WORK/pkg/share/lanroll.toml.in"
tar -czf "$WORK/spk/package.tgz" -C "$WORK/pkg" .

sed -e "s/@VERSION@/$VERSION/" -e "s/@ARCH@/$ARCH/" "$HERE/INFO.in" >"$WORK/spk/INFO"
cp -r "$HERE/conf" "$HERE/scripts" "$WORK/spk/"
chmod 0755 "$WORK/spk/scripts/"*
tar -cf "lanroll-$VERSION-$ARCH.spk" -C "$WORK/spk" INFO package.tgz conf scripts
echo "built lanroll-$VERSION-$ARCH.spk"
