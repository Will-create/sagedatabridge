#!/usr/bin/env bash
# Sage → Sage Data Bridge → files → real importer of SIG Facturation → comparison.
#   interop/run.sh OUTPUT_FOLDER [SAGE_DATABASE…]
# Each case goes through SIG as it is and, if it lacks the creation date, through a copy with sig-date-creation.patch.
# SIG_DIR: Laravel folder of SIG Facturation, with vendor/ and its PHP runtime. It is never written to.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="$(cygpath -m "${1:?output folder}")"; shift
SIG_DIR="$(cygpath -am "${SIG_DIR:-../sig-facturation-desktop/SIG-FACTURATION}")"
PHP="$SIG_DIR/desktop/build/runtime/php/php.exe"
export SIG_DIR SIG_PHP_EXT_DIR="$SIG_DIR/desktop/build/runtime/php/ext" SDB_IT_OUT="$OUT"
mkdir -p "$OUT"

CAS="limites limites-csv volume"
if [ -z "${SKIP_EXPORT:-}" ]; then
  (cd src-tauri && cargo test --bin sage-data-bridge -- --ignored interop_limits interop_volume)
fi
for base in "$@"; do
  [ -n "${SKIP_EXPORT:-}" ] || (cd src-tauri && SDB_IT_DATABASE="$base" cargo test --bin sage-data-bridge -- --ignored --nocapture interop_sage_database)
  CAS="$CAS $base $base-csv"
done

PATCHED="$OUT/sig-corrige"
VARIANTES=2
if grep -q "'created_at'" "$SIG_DIR/app/Import/Catalogue.php"; then
  VARIANTES=1 # this SIG already has the field
else
rm -rf "$PATCHED"; mkdir -p "$PATCHED/app/Import"
cp "$SIG_DIR"/app/Import/{Catalogue,Importeur}.php "$PATCHED/app/Import/"
patch -s -p1 -d "$PATCHED" < interop/sig-date-creation.patch
fi

export APP_ENV=testing DB_CONNECTION=sqlite DB_DATABASE=:memory:
run() { # case, patched folder or nothing, log
  if SDB_CAS="$1" SDB_SIG_PATCHED="$2" "$PHP" -d memory_limit=1G "$SIG_DIR/vendor/phpunit/phpunit/phpunit" --no-configuration \
    --bootstrap interop/bootstrap.php --do-not-cache-result interop/SigImportTest.php > "$OUT/$3.log" 2>&1
  then echo "OK     $3"; else echo "ÉCHEC  $3 (voir $OUT/$3.log)"; return 1; fi
}
# At most JOBS cases at a time; the volume case, the longest, starts first.
JOBS="${JOBS:-3}"
CODE=0
for c in volume ${CAS/volume/}; do
  for p in "" "$PATCHED"; do
    [ -z "$p" ] || [ "$VARIANTES" = 2 ] || continue
    while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ]; do wait -n || CODE=1; done
    run "$c" "$p" "$c${p:+-sig-corrige}" &
  done
done
while [ -n "$(jobs -p)" ]; do wait -n || CODE=1; done
exit $CODE
