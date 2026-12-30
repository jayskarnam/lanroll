#!/bin/sh
. "$(readlink -f "${1:-$(dirname "$0")}")/common.sh"
rm -rf "$WEB"
