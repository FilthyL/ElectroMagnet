#!/bin/bash
# Gets everything ready for Xcode: Node.js for iPhone, the server packed into
# one file, and the Xcode project. Needs a Mac with Xcode and Node.js 20 or newer.
# Usage: ios/prepare.sh [engine entry file, only for testing]
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p .engine

# fetch <file> <address> <sha-256>
fetch() {
  if [ ! -f ".engine/$1" ]; then
    curl -fsSL --retry 3 -o ".engine/$1.part" "$2"
    mv ".engine/$1.part" ".engine/$1"
  fi
  if ! echo "$3  .engine/$1" | shasum -a 256 -c - > /dev/null; then
    echo "$1 doesn't match its checksum" >&2
    rm ".engine/$1"
    exit 1
  fi
}

if [ ! -d .engine/NodeMobile.xcframework ]; then
  fetch node.zip https://github.com/nodejs-mobile/nodejs-mobile/releases/download/v18.20.4/nodejs-mobile-v18.20.4-ios.zip \
    8c5ca3a0d1e38de7f182a5642593e82593b820efd375a14b3ecafc4bcfee620e
  rm -rf .engine/node
  unzip -q .engine/node.zip -d .engine/node
  # A list of internal names only a debugger needs. Without it the app is a good deal smaller.
  for binary in .engine/node/NodeMobile.xcframework/*/NodeMobile.framework/NodeMobile; do
    strip -x "$binary" 2> /dev/null
  done
  codesign --force --sign - .engine/node/NodeMobile.xcframework/*-simulator/NodeMobile.framework
  mv .engine/node/NodeMobile.xcframework .engine/
fi

if [ ! -d ../node_modules/esbuild ]; then
  echo 'Run "npm install" in the main folder first.' >&2
  exit 1
fi
rm -rf .engine/engine
mkdir .engine/engine
cp -R ../public .engine/engine/public
node ../android/engine/build.mjs .engine/engine/engine.mjs "${1:-engine/main.js}" ios

if [ ! -d .engine/xcodegen ]; then
  fetch xcodegen.zip https://github.com/yonaskolb/XcodeGen/releases/download/2.45.4/xcodegen.zip \
    090ec29491aad50aec10631bf6e62253fed733c50f3aab0f5ffc86bc170bdbef
  unzip -q .engine/xcodegen.zip -d .engine
fi
.engine/xcodegen/bin/xcodegen --quiet
