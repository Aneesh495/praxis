#!/usr/bin/env bash
# Evaluates every pure Nix suite in tests/nix with the real Nix evaluator and
# prints one line per suite. Exits non-zero if any suite fails or errors.
#
# Usage: scripts/run_nix_tests.sh [suite.nix ...]
# Requires nix-instantiate. Evaluation is pure, so no store daemon is needed:
# the dummy store is used unless NIX_REMOTE is already set.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}/tests/nix"
export NIX_REMOTE="${NIX_REMOTE:-dummy://}"

if ! command -v nix-instantiate >/dev/null 2>&1; then
    echo "nix-instantiate not found; install Nix to run the pure Nix suites." >&2
    exit 2
fi

if [ "$#" -gt 0 ]; then
    suites=("$@")
else
    suites=()
    for f in test_*.nix; do
        [ "$f" = "test_runner.nix" ] || suites+=("$f")
    done
fi

status=0
for suite in "${suites[@]}"; do
    suite="$(basename "${suite}")"
    expr="let s = import ./${suite}; failing = map (r: r.name) (builtins.filter (r: !r.passed) s.results); in \"\${toString s.passed}/\${toString s.total}\" + (if failing == [] then \"\" else \" failing: \" + builtins.concatStringsSep \", \" failing)"
    if out="$(nix-instantiate --eval --strict -E "${expr}" 2>&1)"; then
        out="${out#\"}"; out="${out%\"}"
        case "${out}" in
            *failing:*) echo "[FAIL]  ${suite}  ${out}"; status=1 ;;
            *) echo "[PASS]  ${suite}  ${out}" ;;
        esac
    else
        echo "[ERROR] ${suite}  $(printf '%s\n' "${out}" | grep 'error: .' | tail -n 1 | sed 's/^ *//')"
        status=1
    fi
done
exit "${status}"
