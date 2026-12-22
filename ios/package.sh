#!/bin/bash
# Builds the app for iPhone and packs it as an .ipa. It isn't signed: the
# sideloading tool that installs it does that, with your own Apple ID.
# Usage: ios/package.sh <output file>
set -euo pipefail
out=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
cd "$(dirname "$0")"
./prepare.sh phone

xcodebuild build -quiet -project ElectroMagnet.xcodeproj -scheme ElectroMagnet -configuration Release \
  -destination 'generic/platform=iOS' -derivedDataPath build/phone \
  ENGINE=phone CODE_SIGNING_ALLOWED=NO CURRENT_PROJECT_VERSION="${BUILD_NUMBER:-1}"

rm -rf build/Payload "$out"
mkdir build/Payload
cp -R build/phone/Build/Products/Release-iphoneos/ElectroMagnet.app build/Payload/
program=build/Payload/ElectroMagnet.app/ElectroMagnet
[ "$(lipo -archs "$program")" = arm64 ]
# The licences are inside, and nothing that is only for testing.
grep -qa 'librqbit 9' "$program"
for word in TEST_PEER TEST_LOSE_CONNECTIONS electromagnet_lose_connections notes.log; do
  if grep -qa "$word" "$program"; then echo "$word must not be in the released app" >&2; exit 1; fi
done
(cd build && zip -qry -9 "$out" Payload)
ls -l "$program" "$out"
