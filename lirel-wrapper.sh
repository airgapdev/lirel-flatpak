#!/bin/sh
set -eu

LYRA_DIR="/app/lib/lyra"
export LD_LIBRARY_PATH="$LYRA_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export PATH="$LYRA_DIR${PATH:+:$PATH}"

is_cli() {
    while [ "${1:-}" = --mock ]; do shift; done
    case "${1:-}" in
        --json|--remote|--standalone|--type|--type=*|--limit|--limit=*|-h|--help|-V|--version)
            return 0 ;;
        --) shift ;;
    esac
    case "${1:-}" in
        tui|play|pause|toggle|next|prev|previous|stop|seek|vol|volume|status|queue|search|library|album|playlist|artist|lyrics|help|version)
            return 0 ;;
        *) return 1 ;;
    esac
}

if is_cli "$@"; then
    exec "$LYRA_DIR/lyra-cli" "$@"
fi
exec "$LYRA_DIR/lyra" "$@"
