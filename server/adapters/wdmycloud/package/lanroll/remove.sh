#!/bin/sh
# Removes the app. The photo store, NAS key and settings are kept.
HERE=$(readlink -f "$1")
[ "$(basename "$HERE")" = lanroll ] && rm -rf "$HERE"
exit 0
