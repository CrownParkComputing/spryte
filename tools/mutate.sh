#!/usr/bin/env bash
set -u
cd "$(cd "$(dirname "$0")/.." && pwd)"
LOGDIR=${TMPDIR:-$PWD/target}; mkdir -p "$LOGDIR"
FILE=$1; PKG=$2; TEST=$3; PATCH=$4; LABEL=$5
# baseline: the test must exist, run, and pass before we break anything
CARGO_BUILD_JOBS=3 timeout 600 cargo test --release -p "$PKG" --lib "$TEST" >"$LOGDIR/base.log" 2>&1
BASE_RC=$?
RAN=$(grep -oE '^test result: ok\. [0-9]+ passed' "$LOGDIR/base.log" | grep -oE '[0-9]+' | head -1)
if [ "$BASE_RC" -ne 0 ] || [ -z "${RAN:-}" ] || [ "$RAN" -eq 0 ]; then
  printf '%-52s %s\n' "$LABEL" "BASELINE BROKEN (ran ${RAN:-0} tests)"; exit 2
fi
python3 "$PATCH" || { printf '%-52s %s\n' "$LABEL" "patch did not apply"; exit 2; }
if CARGO_BUILD_JOBS=3 timeout 600 cargo test --release -p "$PKG" --lib "$TEST" >"$LOGDIR/mut.log" 2>&1; then
  RESULT="NO TEETH - still passed"
elif grep -q 'error\[E' "$LOGDIR/mut.log"; then
  RESULT="(did not compile)"
else
  RESULT="caught it ($RAN test(s) guard this)"
fi
git checkout -- "$FILE"
printf '%-52s %s\n' "$LABEL" "$RESULT"
