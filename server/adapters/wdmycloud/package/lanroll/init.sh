#!/bin/sh
# At every boot and after installing: puts the app's page in the dashboard.
HERE=$(readlink -f "$1")
. "$HERE/common.sh"
mkdir -p "$WEB"
ln -sf "$HERE"/web/* "$WEB"/
