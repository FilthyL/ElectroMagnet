#!/bin/bash
# Tests the app in an iPhone Simulator. Fails if anything doesn't work.
# Usage: ios/simulator/run.sh <folder for pictures and logs>
set -euo pipefail
mkdir -p "$1"
out=$(cd "$1" && pwd)
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'kill "${seeder:-}" 2> /dev/null || true; rm -rf "$work"' EXIT
phone=$(xcrun simctl list devices available -j | node -e '
  const all = Object.entries(JSON.parse(require("fs").readFileSync(0)).devices)
    .filter(([system]) => /iOS/.test(system)).flatMap(([system, list]) => list.map(d => ({ ...d, system })))
  const d = all.filter(d => /^iPhone \d+( Pro)?$/.test(d.name)).pop() || all.pop()
  console.error(`Using ${d.name}, ${d.system.split(".").pop()}`)
  console.log(d.udid)')
xcrun simctl bootstatus "$phone" -b > /dev/null

# test <name of the test>
test() {
  xcodebuild test -project ElectroMagnet.xcodeproj -scheme ElectroMagnet -destination "id=$phone" \
    -derivedDataPath build/simulator -only-testing:"Tests/AppTests/$1" -retry-tests-on-failure -test-iterations "$2" \
    > "$out/$1.log" 2>&1 || { grep -E 'error:|failed|Failing|t = ' "$out/$1.log" | tail -80; return 1; }
  echo "Passed: $1"
}
container() { xcrun simctl get_app_container "$phone" app.electromagnet data; }

export TEST_RUNNER_PHOTOS=$out TEST_RUNNER_PEER=127.0.0.1:42111

# The engine exactly as it is released, with a small torrent from archive.org.
# Tried again if it fails, because that site isn't always quick to answer.
./prepare.sh
export TEST_RUNNER_SEARCH=${SEARCH:-haiku}
test testSearchAndDownload 3
echo 'Downloaded from archive.org:'
(cd "$(container)/Documents" && find . -type f -exec ls -l {} +)
[ -n "$(find "$(container)/Documents" -type f -size +0)" ]
xcrun simctl uninstall "$phone" app.electromagnet

# The same app with the test engine, and a peer on this computer.
node simulator/seeder.mjs "$work" 42111 > "$out/seeder.log" 2>&1 &
seeder=$!
for _ in $(seq 60); do grep -q ready "$out/seeder.log" && break; sleep 1; done
TEST_RUNNER_FIRST_MAGNET=$(cat "$work/first test file.magnet")
TEST_RUNNER_SECOND_MAGNET=$(cat "$work/second test file.magnet")
export TEST_RUNNER_FIRST_MAGNET TEST_RUNNER_SECOND_MAGNET
./prepare.sh simulator/engine.js
engine_log() { cat "$(container)/Library/Application Support/engine/status/engine.log" || true; }
test testMagnetLink 1 || { engine_log; exit 1; }
engine_log
test testComingBack 1 || { engine_log; exit 1; }
engine_log | tee "$out/engine.log"
grep -q 'the connections were gone, starting new ones' "$out/engine.log"
for name in 'first test file' 'second test file'; do
  cmp "$work/shared/$name.bin" "$(container)/Documents/$name.bin"
  echo "Arrived in one piece: $name"
done
