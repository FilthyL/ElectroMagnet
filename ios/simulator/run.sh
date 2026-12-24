#!/bin/bash
# Tests the app in an iPhone Simulator, after build.sh. Fails if anything doesn't work.
# Usage: ios/simulator/run.sh <folder for pictures and logs> <names of tests>...
set -euo pipefail
mkdir -p "$1"
results=$(cd "$1" && pwd)
shift
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'kill "${peer:-}" "${switch:-}" 2> /dev/null || true; rm -rf "$work"' EXIT
python3 simulator/peer.py "$work" 42111 > "$results/peer.log" 2>&1 &
peer=$!

# The newest ordinary iPhone.
read -r phone name <<< "$(xcrun simctl list devices available -j | python3 -c '
import json, re, sys
found = [([int(n) for n in re.findall(r"\d+", system)], d["name"], d["udid"])
         for system, devices in json.load(sys.stdin)["devices"].items() if "iOS" in system
         for d in devices if re.fullmatch(r"iPhone \d+", d["name"])]
version, name, udid = max(found)
print(udid, name + ", iOS " + ".".join(map(str, version)))')"
echo "Using $name"
xcrun simctl bootstatus "$phone" -b > /dev/null

# "On My iPhone" in the Files app, with a folder to choose. It appears when that app is first used.
xcrun simctl launch "$phone" com.apple.DocumentsApp > /dev/null
storage=
for _ in $(seq 60); do
  for group in "$HOME/Library/Developer/CoreSimulator/Devices/$phone/data/Containers/Shared/AppGroup"/*; do
    if /usr/libexec/PlistBuddy -c 'Print MCMMetadataIdentifier' "$group/.com.apple.mobile_container_manager.metadata.plist" 2> /dev/null | grep -qx group.com.apple.FileProvider.LocalStorage; then
      storage="$group/File Provider Storage"
    fi
  done
  if [ -d "$storage" ]; then break; fi
  sleep 1
done
mkdir -p "$storage/Films"
xcrun simctl terminate "$phone" com.apple.DocumentsApp || true

# A simulator that has just started is busy with itself for minutes, and too slow to be used.
sleep 60
for _ in $(seq 60); do
  load=$(sysctl -n vm.loadavg | awk '{ print int($2) }')
  if [ "$load" -lt 4 ]; then break; fi
  sleep 10
done
echo "Ready after $SECONDS seconds, load $(sysctl -n vm.loadavg)"

# A test asks for the dark or the light mode by writing it here. Asking from inside the simulator isn't always heard.
(
  now=light
  while sleep 0.5; do
    wanted=$(cat "$results/appearance" 2> /dev/null || true)
    if [ -n "$wanted" ] && [ "$wanted" != "$now" ] && xcrun simctl ui "$phone" appearance "$wanted"; then now=$wanted; fi
  done
) &
switch=$!

# try <name of the test>: once, with a newly installed app
try() {
  local kind=test log="$results/$1.log" app began
  began=$(date +%s)
  if [ "$1" = testSearchAndDownload ]; then kind=simulator; fi
  app="build/$kind/Build/Products/Release-iphonesimulator/ElectroMagnet.app"
  xcrun simctl uninstall "$phone" app.electromagnet || true # there is nothing to remove the first time
  xcrun simctl install "$phone" "$app"
  rm -f "$results/notes.txt"
  # Whatever starts with TEST_RUNNER_ reaches the test, without that.
  if TEST_RUNNER_RESULTS="$results" TEST_RUNNER_PEER=127.0.0.1:42111 TEST_RUNNER_SHARED="$work" TEST_RUNNER_FILMS="$storage/Films" \
    TEST_RUNNER_SEARCH="${SEARCH:-haiku}" TEST_RUNNER_DATA="$(xcrun simctl get_app_container "$phone" app.electromagnet data)" \
    xcodebuild test-without-building -xctestrun "$(ls "build/$kind/Build/Products"/*.xctestrun)" -destination "id=$phone" \
    -only-testing:"Tests/AppTests/$1" > "$log" 2>&1 && grep -q "$1.*passed" "$log"; then
    echo "Passed: $1"
    cat "$results/notes.txt" 2> /dev/null || true
  elif grep -q 'test runner failed to initialize' "$log" && [ "${2:-1}" -lt 4 ]; then
    # The simulator wasn't ready, so the test never began.
    echo "Not started: $1"
    try "$1" "$((${2:-1} + 1))"
  else
    echo "Failed: $1"
    grep -aiE 'crash|restarting after|exited|fatal error' "$log" | head -5 || true
    python3 simulator/crashes.py "$began" || true
    grep -E 'error:|    t = ' "$log" | tail -40 || tail -40 "$log"
    cat "$results/notes.txt" 2> /dev/null || true
    return 1
  fi
}

failed=0
for test in "$@"; do
  if [ "$test" = testSearchAndDownload ]; then
    # Up to three times, because archive.org isn't always quick to answer.
    try "$test" || { sleep 60; try "$test"; } || { sleep 120; try "$test"; } || failed=1
  else
    try "$test" || failed=1
  fi
done
exit "$failed"
