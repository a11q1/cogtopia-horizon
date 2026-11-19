#!/usr/bin/env bash
set -u

launcher=/home/aq0/Applications/horizon-launcher.AppImage
server='Cogtopia Earth Pregen'
tag=cogtopia-earth-pregen

status() {
  "$launcher" servers run "$server" -- cmd pregen status 2>&1 || true
}

wait_until_idle() {
  local output loops=0
  while true; do
    output="$(status)"
    if [[ $output != Pregenerating* ]]; then
      logger -t "$tag" -- "$output"
      return
    fi
    if (( loops % 10 == 0 )); then
      logger -t "$tag" -- "$output"
    fi
    loops=$((loops + 1))
    sleep 30
  done
}

# The western half was started interactively. Wait for it before scheduling the
# eastern half so Horizon never has two pregeneration jobs at once.
wait_until_idle

east_start="$("$launcher" servers run "$server" -- cmd pregen start 7680 square 5632 0 2>&1)"
logger -t "$tag" -- "$east_start"
if [[ $east_start != Pregenerating* ]]; then
  exit 1
fi

wait_until_idle
"$launcher" servers run "$server" -- stop
logger -t "$tag" -- 'Both Earth pregeneration areas completed; server stopped cleanly.'
