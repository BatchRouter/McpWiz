#!/usr/bin/env bash
set -euo pipefail

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -m 700 "$scratch/runtime"
cp "$1" "$scratch/mcpwiz-desktop"

export XDG_CACHE_HOME="$scratch/cache" XDG_CONFIG_HOME="$scratch/config" XDG_DATA_HOME="$scratch/data"
export XDG_RUNTIME_DIR="$scratch/runtime" XDG_STATE_HOME="$scratch/state" LIBGL_ALWAYS_SOFTWARE=1
# Without -noreset, Xvfb restarts after each xdotool call and can cut off the starting app.
env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET dbus-run-session -- xvfb-run -a -s "-screen 0 1280x920x24 -noreset -nolisten tcp" bash -se -- "$1" "$scratch" <<'SMOKE'
check_window() (
    "$@" &
    app=$!
    trap 'kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true' EXIT
    for ((attempt = 0; attempt < 120; attempt++)); do
        kill -0 "$app"
        if xdotool search --all --onlyvisible --pid "$app" --name '^McpWiz$' >/dev/null 2>&1; then
            printf '%s opened its McpWiz desktop window.\n' "$*"
            exit 0
        fi
        sleep .25
    done
    printf 'Timed out waiting for the McpWiz window from %s.\n' "$*" >&2
    exit 1
)

check_window "$1" desktop --root "$2"
check_window "$2/mcpwiz-desktop"
SMOKE
