# Source this in every shell before npm, node or electron:  . app/scripts/env.sh
# It keeps every cache and temporary file of the build inside the repository folder (.cache/, not committed).
_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && { pwd -W 2>/dev/null || pwd; })"
export npm_config_cache="$_root/.cache/npm"
export ELECTRON_CACHE="$_root/.cache/electron"
export electron_config_cache="$_root/.cache/electron"
export ELECTRON_BUILDER_CACHE="$_root/.cache/electron-builder"
export PLAYWRIGHT_BROWSERS_PATH="$_root/.cache/playwright"
export npm_config_update_notifier=false npm_config_fund=false npm_config_audit=false
export TEMP="$_root/.cache/tmp" TMP="$_root/.cache/tmp" TMPDIR="$_root/.cache/tmp"
export MECHMESH_USER_DATA="$_root/.cache/electron-user"     # the app keeps its own data here while we test
unset ELECTRON_RUN_AS_NODE                                  # else Electron starts as plain Node
# On the Windows PC: use the mechmesh.exe that was built into .cache/bin/, if nothing else is named.
case "${OSTYPE:-}" in msys* | cygwin*) [ -z "${MECHMESH_BIN:-}" ] && [ -f "$_root/.cache/bin/mechmesh.exe" ] && export MECHMESH_BIN="$_root/.cache/bin/mechmesh.exe" ;; esac
mkdir -p "$TEMP" "$npm_config_cache" "$electron_config_cache" "$MECHMESH_USER_DATA"
unset _root
