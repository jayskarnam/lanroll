#!/bin/sh
. "$(readlink -f "${1:-$(dirname "$0")}")/common.sh"
if running; then
    kill "$(cat "$PID")"
    i=0
    while running && [ $i -lt 10 ]; do sleep 1; i=$((i + 1)); done
    running && kill -9 "$(cat "$PID")"
fi
echo stopped >"$PID"
exit 0
