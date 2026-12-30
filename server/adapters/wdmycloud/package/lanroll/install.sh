#!/bin/sh
# $1: where the app was unpacked, $2: the folder apps live in.
cp -rf "$(readlink -f "$1")" "$2"
