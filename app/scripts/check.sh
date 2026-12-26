#!/usr/bin/env bash
# All checks of the app: rules, types, unit tests, and tests in the real window. Stops at the first one that fails.
# On a Linux machine without a screen: xvfb-run -a bash scripts/check.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
. scripts/env.sh
npm run lint
npm run typecheck
npm test
npm run test:window
echo "all checks passed"
