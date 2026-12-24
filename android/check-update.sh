#!/bin/bash
# Android only installs an update that is signed with the same key as the version on the
# phone, and that has a higher number. Fails if the new app isn't such an update.
# Usage: android/check-update.sh <old.apk> <new.apk>
set -euo pipefail
tools=$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 | sort -V | tail -1)
signer() { "$tools/apksigner" verify --min-sdk-version 29 --print-certs "$1" | sed -n 's/^Signer #1 certificate SHA-256 digest: //p'; }
about() { "$tools/aapt2" dump badging "$1" | sed -n "s/^package: .*\b$2='\([^']*\)'.*/\1/p" | head -1; }

problem=0
for what in signer name; do
  if [ "$what" = signer ]; then old=$(signer "$1") new=$(signer "$2"); else old=$(about "$1" name) new=$(about "$2" name); fi
  if [ -z "$old" ] || [ "$old" != "$new" ]; then echo "The $what differs: $old, now $new"; problem=1; fi
done
old=$(about "$1" versionCode) new=$(about "$2" versionCode)
if ! [ "$new" -gt "$old" ]; then echo "The number has to be higher: $old, now $new"; problem=1; fi
if [ "$problem" = 0 ]; then echo "Installs over the last version ($old, now $new)"; fi
exit "$problem"
