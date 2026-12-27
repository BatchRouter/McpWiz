#!/bin/sh
# Start the bundled McpWiz build for this macOS or Linux machine.
# MCP Bundle manifests select a command by operating system only, so this picks the CPU architecture.
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
case "$(uname -s)/$(uname -m)" in
    Darwin/arm64 | Darwin/aarch64) target=aarch64-apple-darwin ;;
    Darwin/x86_64) target=x86_64-apple-darwin ;;
    Linux/x86_64 | Linux/amd64) target=x86_64-unknown-linux-gnu ;;
    Linux/aarch64 | Linux/arm64) target=aarch64-unknown-linux-gnu ;;
    *)
        echo "mcpwiz: this bundle has no build for $(uname -s) $(uname -m). Install McpWiz from https://github.com/BatchRouter/McpWiz/releases instead." >&2
        exit 1
        ;;
esac

binary="$here/$target/mcpwiz"
# Some ZIP extractors drop the Unix execute bit.
if [ ! -x "$binary" ]; then
    chmod 755 "$binary"
fi

# Desktop apps often start servers with a short PATH. Add the bin directory the Wiz installers use.
if [ -n "${HOME:-}" ]; then
    PATH="${PATH:-/usr/bin:/bin}:${XDG_BIN_HOME:-$HOME/.local/bin}"
    export PATH
fi

exec "$binary" "$@"
