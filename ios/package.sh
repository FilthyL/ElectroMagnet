#!/bin/bash
# Builds the app for iPhone and packs it as an .ipa. It isn't signed: the
# sideloading tool that installs it does that, with your own Apple ID.
# Usage: ios/package.sh <output file>
set -euo pipefail
out=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
cd "$(dirname "$0")"
./prepare.sh

xcodebuild build -quiet -project ElectroMagnet.xcodeproj -scheme ElectroMagnet -configuration Release \
  -destination 'generic/platform=iOS' -derivedDataPath build/phone \
  CODE_SIGNING_ALLOWED=NO CURRENT_PROJECT_VERSION="${BUILD_NUMBER:-1}"

rm -rf build/Payload "$out"
mkdir build/Payload
cp -R build/phone/Build/Products/Release-iphoneos/ElectroMagnet.app build/Payload/
app=build/Payload/ElectroMagnet.app
[ "$(lipo -archs "$app/ElectroMagnet")" = arm64 ]
[ "$(lipo -archs "$app/Frameworks/NodeMobile.framework/NodeMobile")" = arm64 ]
cmp .engine/engine/engine.mjs "$app/engine/engine.mjs"
if grep -q TEST_ "$app/engine/engine.mjs"; then echo 'The test engine must not be released' >&2; exit 1; fi
(cd build && zip -qry -9 "$out" Payload)
ls -l "$out"
