#!/bin/bash
# Builds the engine and creates the Xcode project. Needs a Mac with Xcode and Rust.
#
#   ios/prepare.sh phone       the engine for iPhones
#   ios/prepare.sh simulator   the same engine, for the simulator on this Mac
#   ios/prepare.sh test        for the simulator, with extra calls for the tests
set -euo pipefail
cd "$(dirname "$0")"
kind=$1

case "$(uname -m)" in
  arm64) simulator=aarch64-apple-ios-sim ;;
  *) simulator=x86_64-apple-ios ;;
esac
options=()
case "$kind" in
  phone) target=aarch64-apple-ios ;;
  simulator) target=$simulator ;;
  test)
    target=$simulator
    options=(--features testing)
    # Faster to build. How small it is doesn't matter here.
    export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
    ;;
  *) echo "phone, simulator or test?" >&2; exit 1 ;;
esac

# Each kind has a folder of its own, so that they can't be mixed up.
export IPHONEOS_DEPLOYMENT_TARGET=16.4 CARGO_TARGET_DIR="$PWD/.engine/build-$kind"
rustup target add "$target"
(cd ../engine && cargo rustc --locked --release --lib --crate-type staticlib --target "$target" ${options[@]+"${options[@]}"})
mkdir -p ".engine/$kind"
cp "$CARGO_TARGET_DIR/$target/release/libelectromagnet.a" ".engine/$kind/"

if [ ! -d .engine/xcodegen ]; then
  curl -fsSL --retry 3 -o .engine/xcodegen.zip https://github.com/yonaskolb/XcodeGen/releases/download/2.45.4/xcodegen.zip
  if ! echo "090ec29491aad50aec10631bf6e62253fed733c50f3aab0f5ffc86bc170bdbef  .engine/xcodegen.zip" | shasum -a 256 -c - > /dev/null; then
    rm .engine/xcodegen.zip
    echo "XcodeGen doesn't match its checksum" >&2
    exit 1
  fi
  unzip -q .engine/xcodegen.zip -d .engine
fi
.engine/xcodegen/bin/xcodegen --quiet
