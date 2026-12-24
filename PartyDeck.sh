#!/bin/sh
# Starts the PartyDeck built in this folder. Steam only lets you add scripts, not plain executables.
exec "$(dirname "$(readlink -f "$0")")/target/release/partydeck" "$@"
