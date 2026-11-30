#!/usr/bin/env bash
set -euo pipefail

echo "Building influence-android native libraries via cargo-ndk..."
cargo ndk \
  -t arm64-v8a \
  -t armeabi-v7a \
  -o android/app/src/main/jniLibs \
  build -p influence-android --release

if [[ "${1:-}" == "--apk" ]]; then
  cd android
  if [[ -x "./gradlew" ]]; then
    ./gradlew assembleDebug
  else
    gradle assembleDebug
  fi
fi

echo "Done."
