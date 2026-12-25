#!/bin/sh
# Xcode calls this to build the Rust half. It needs nothing but Cargo, so Xcode can build the app alone.
set -eu
app="$(cd "$SRCROOT/../.." && pwd)"
case "$PLATFORM_NAME" in iphonesimulator) target=aarch64-apple-ios-sim ;; *) target=aarch64-apple-ios ;; esac
[ "$CONFIGURATION" = release ] && profile=release || profile=debug
out="${CARGO_TARGET_DIR:-$app/../../target}"
# A clean environment: Xcode's points everything at the phone, and build scripts run on the Mac.
# Its PATH comes last, because the compiler in it does not know where the Mac's own headers are.
set -- HOME="$HOME" PATH="${CARGO_HOME:-$HOME/.cargo}/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH" \
  IPHONEOS_DEPLOYMENT_TARGET="$IPHONEOS_DEPLOYMENT_TARGET" CARGO_TARGET_DIR="$out"
for name in CARGO_HOME RUSTUP_HOME RUSTC_WRAPPER SCCACHE_DIR SCCACHE_CACHE_SIZE SCCACHE_IDLE_TIMEOUT CARGO_BUILD_JOBS CARGO_INCREMENTAL CARGO_PROFILE_DEV_DEBUG DEVELOPER_DIR TMPDIR; do
  eval "value=\${$name:-}"; [ -z "$value" ] || set -- "$@" "$name=$value"
done
[ "$profile" = release ] && set -- "$@" cargo build --release || set -- "$@" cargo build
cd "$app"
env -i "$@" --lib --target "$target" --features tauri/custom-protocol
lib="$out/$target/$profile/libnbk_$(basename "$app" | tr - _).a"
mkdir -p "$SRCROOT/Externals/arm64/$CONFIGURATION"
cp "$lib" "$SRCROOT/Externals/arm64/$CONFIGURATION/libapp.a"
