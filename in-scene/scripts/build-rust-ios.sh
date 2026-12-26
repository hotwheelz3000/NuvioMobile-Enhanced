#!/usr/bin/env bash
# Builds the Rust library for iPhone, where composeApp/build.gradle.kts looks for it.
set -euo pipefail
module="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "${module}/rust"
rustup target add aarch64-apple-ios
IPHONEOS_DEPLOYMENT_TARGET=16.1 cargo build --release --locked --lib --target aarch64-apple-ios
mkdir -p "${module}/build/ios"
cp target/aarch64-apple-ios/release/libinscene.a "${module}/build/ios/"
ls -lh "${module}/build/ios/libinscene.a"
