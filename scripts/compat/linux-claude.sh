#!/bin/sh
# Run with sh on an isolated Linux x86_64 guest or host. No installer or login.
set -eu
if [ "$(uname -s)" != Linux ] || [ "$(uname -m)" != x86_64 ] ||
   [ ! -r /proc/sys/kernel/osrelease ] ||
   grep -qiE 'microsoft|wsl' /proc/sys/kernel/osrelease ||
   [ -n "${WSL_INTEROP:-}${WSL_DISTRO_NAME:-}" ]; then
    echo 'A standalone Linux x86_64 kernel is required' >&2
    exit 2
fi
if [ "$#" -lt 1 ] || [ "$#" -gt 2 ] || [ ! -f "$1" ] || [ ! -x "$1" ]; then
    echo 'Usage: sh scripts/compat/linux-claude.sh /absolute/path/to/claude [/absolute/path/to/chm]' >&2
    exit 2
fi
case "$1" in
    /*) ;;
    *) echo 'An absolute binary path is required' >&2; exit 2 ;;
esac

# Anthropic signed manifest, 2.1.220 linux-x64 (glibc). See docs/linux-claude.md.
expected=674f61f20ff306f3100cf9200e4c36c4b70278b5bef2884549819b942a89c863
actual=$(sha256sum < "$1")
if [ "${actual%% *}" != "$expected" ]; then
    echo 'Unexpected Claude Code binary' >&2
    exit 2
fi
if [ "$#" -eq 2 ]; then
    case "$2" in
        /*) [ -f "$2" ] && [ -x "$2" ] || exit 2 ;;
        *) echo 'An absolute CHM path is required' >&2; exit 2 ;;
    esac
    exec node "$(dirname "$0")/claude.mjs" "$1" --chm "$2"
fi
exec node "$(dirname "$0")/claude.mjs" "$1"
