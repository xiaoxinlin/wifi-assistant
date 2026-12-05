#!/usr/bin/env bash
# Builds the Rust core (rust/ -> libwifi_core.so) for Android (arm64-v8a and
# armeabi-v7a) and copies each library into android/app/src/main/jniLibs/<abi>,
# where Gradle packages it into the APK. Both ABIs are always built, so one
# APK runs on every device.
#
# Usage:
#   ./scripts/build_rust_backend.sh
#   ./scripts/build_rust_backend.sh --profile debug
#
# The pinned NDK revision must be installed (under $ANDROID_NDK_HOME or
# $ANDROID_HOME); any other revision is a hard error, never a silent fallback.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_DIR="$(dirname "$SCRIPT_DIR")"
MANIFEST="$APP_DIR/rust/Cargo.toml"
PINNED_NDK_VERSION="28.2.13676358"
# Matches android/app/build.gradle.kts (flutter.minSdkVersion).
MIN_API=24
LIB_NAME="libwifi_core.so"

PROFILE=release
usage() {
  echo "Usage: $0 [--profile <release|debug>|--profile=<release|debug>]" >&2
}
while [ "$#" -gt 0 ]; do
  case "$1" in
    --profile)
      if [ "$#" -lt 2 ]; then
        echo "错误：--profile 需要一个取值（release|debug）。" >&2
        usage
        exit 2
      fi
      case "$2" in
        release|debug) PROFILE="$2" ;;
        *) echo "错误：--profile 取值无效：$2（应为 release|debug）。" >&2; exit 2 ;;
      esac
      shift 2 ;;
    --profile=*)
      case "${1#--profile=}" in
        release|debug) PROFILE="${1#--profile=}" ;;
        *) echo "错误：--profile 取值无效：${1#--profile=}（应为 release|debug）。" >&2; exit 2 ;;
      esac
      shift ;;
    *) echo "错误：未知参数 $1。" >&2; usage; exit 2 ;;
  esac
done

# Locate the pinned NDK: an explicit ANDROID_NDK_HOME wins, otherwise the
# standard SDK layout under ANDROID_HOME.
NDK_ROOT_CANDIDATES=()
if [ -n "${ANDROID_NDK_HOME:-}" ]; then
  NDK_ROOT_CANDIDATES+=("$ANDROID_NDK_HOME/ndk/$PINNED_NDK_VERSION" "$ANDROID_NDK_HOME")
fi
if [ -n "${ANDROID_HOME:-}" ]; then
  NDK_ROOT_CANDIDATES+=("$ANDROID_HOME/ndk/$PINNED_NDK_VERSION")
fi
NDK_ROOT=""
for candidate in "${NDK_ROOT_CANDIDATES[@]}"; do
  if [ -f "$candidate/source.properties" ]; then
    NDK_ROOT="$candidate"
    break
  fi
done
if [ -z "$NDK_ROOT" ]; then
  echo "错误：找不到 NDK $PINNED_NDK_VERSION。请先安装：" >&2
  echo "  sdkmanager \"ndk;$PINNED_NDK_VERSION\"" >&2
  echo "并设置 ANDROID_HOME（或 ANDROID_NDK_HOME 指向 SDK/NDK 目录）。" >&2
  exit 1
fi
echo "NDK: $NDK_ROOT"

TOOLCHAIN_BIN="$NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin"
if [ ! -d "$TOOLCHAIN_BIN" ]; then
  # Windows checkouts run the script under WSL/Git Bash against a Windows NDK.
  TOOLCHAIN_BIN="$NDK_ROOT/toolchains/llvm/prebuilt/windows-x86_64/bin"
fi
if [ ! -d "$TOOLCHAIN_BIN" ]; then
  echo "错误：NDK 工具链目录不存在：$NDK_ROOT/toolchains/llvm/prebuilt/*" >&2
  exit 1
fi
export PATH="$TOOLCHAIN_BIN:$PATH"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN_BIN/aarch64-linux-android${MIN_API}-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$TOOLCHAIN_BIN/armv7a-linux-androideabi${MIN_API}-clang"
# C crates (ring) build through cc-rs, which guesses "<triple>-clang" — the
# pre-r19 name. Modern NDKs only ship the API-prefixed wrappers, so name them
# (and llvm-ar) explicitly.
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export CC_armv7_linux_androideabi="$CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER"
export CXX_aarch64_linux_android="${CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER}++"
export CXX_armv7_linux_androideabi="${CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER}++"
export AR_aarch64_linux_android="$TOOLCHAIN_BIN/llvm-ar"
export AR_armv7_linux_androideabi="$TOOLCHAIN_BIN/llvm-ar"

for abi in aarch64-linux-android armv7-linux-androideabi; do
  echo "== cargo build --release --target $abi"
  cargo build --manifest-path "$MANIFEST" --locked --release --target "$abi"
done

JNILIBS="$APP_DIR/android/app/src/main/jniLibs"
for abi_dir in aarch64-linux-android:arm64-v8a armv7-linux-androideabi:armeabi-v7a; do
  target="${abi_dir%%:*}"
  abi="${abi_dir##*:}"
  out="$JNILIBS/$abi/$LIB_NAME"
  mkdir -p "$(dirname "$out")"
  cp "rust/target/$target/release/$LIB_NAME" "$out"
  echo "installed: $out"
done
