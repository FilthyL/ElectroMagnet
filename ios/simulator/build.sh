#!/bin/bash
# Builds the app twice for the simulator: with the engine as it is released, and
# with extra calls for the tests.
# Usage: ios/simulator/build.sh
set -euo pipefail
cd "$(dirname "$0")/.."
for kind in simulator test; do
  ./prepare.sh "$kind"
  more=()
  if [ "$kind" = test ]; then more=(SWIFT_ACTIVE_COMPILATION_CONDITIONS=TESTING 'OTHER_SWIFT_FLAGS=-Xcc -DTESTING'); fi
  xcodebuild build-for-testing -quiet -project ElectroMagnet.xcodeproj -scheme ElectroMagnet \
    -destination 'generic/platform=iOS Simulator' -derivedDataPath "build/$kind" \
    ONLY_ACTIVE_ARCH=NO ARCHS="$(uname -m)" ENGINE="$kind" ${more[@]+"${more[@]}"}
done
