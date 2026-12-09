#!/bin/sh

STAGE="${CADMUS_BENCH_STAGE:?CADMUS_BENCH_STAGE must be set}"

cleanup() {
  rm -rf "$STAGE/report"
  if [ -d "$STAGE/scratch/report" ]; then
    mv "$STAGE/scratch/report" "$STAGE/report"
  fi
  rm -rf "$STAGE/scratch"
}

cd "$STAGE" || exit 1
trap cleanup EXIT
rm -rf scratch criterion report
mkdir scratch
df -h "$STAGE"

# Building the Kobo device reads PLATFORM, PRODUCT, MODEL_NUMBER, WIFI_MODULE and
# INTERFACE, which the boot scripts export to Nickel and Cadmus but not to an SSH
# session. Borrow them from whichever of the two is running.
APP_PID=$(pidof -s nickel || pidof -s cadmus)
if [ -n "$APP_PID" ]; then
  # shellcheck disable=SC2046
  export $(tr '\0' '\n' <"/proc/$APP_PID/environ" | grep -E '^(PLATFORM|PRODUCT|MODEL_NUMBER|WIFI_MODULE|INTERFACE)=')
fi
if [ -z "$MODEL_NUMBER" ] && [ -e /mnt/onboard/.kobo/version ]; then
  MODEL_NUMBER=$(cut -f 6 -d ',' /mnt/onboard/.kobo/version | sed -e 's/^[0-]*//')
  export MODEL_NUMBER
fi

CADMUS_BENCH_DIR="$STAGE/scratch" \
  LD_LIBRARY_PATH="$STAGE/libs" \
  CRITERION_HOME="$STAGE/criterion" \
  ./bench --bench "$@"
