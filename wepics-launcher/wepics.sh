#!/usr/bin/env sh
# Thin wrapper for the Wepics launcher. Install it next to the `wepics` binary.
set -eu
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
exec "$dir/wepics" "$@"