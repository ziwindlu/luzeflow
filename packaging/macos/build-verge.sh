#!/bin/bash
set -euo pipefail
umask 022

packaging=$(cd "$(dirname "$0")" && pwd -P)
root=$(cd "$packaging/../.." && pwd -P)
fork="$root/apps/verge"
sidecar="$fork/src-tauri/sidecar"
app="$fork/target/release/bundle/macos/Luzeflow.app"
cargo=${CARGO:-cargo}
pnpm=${PNPM:-pnpm}
# Use one preview profile for the daemon/helper workspace and the GUI workspace.
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.100.1}"
export CARGO_PROFILE_RELEASE_DEBUG="${CARGO_PROFILE_RELEASE_DEBUG:-0}"
export CARGO_PROFILE_RELEASE_LTO="${CARGO_PROFILE_RELEASE_LTO:-false}"
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS="${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-16}"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"

die() { echo "error: $*" >&2; exit 1; }
[[ $(uname -s) == Darwin && $EUID != 0 ]] || die 'build the macOS preview as your desktop user'
[[ -f "$fork/src-tauri/tauri.macos.conf.json" ]] || die "missing fork at $fork"

cd "$root"
arch=$(uname -m)
case "$arch" in
    arm64) triple=aarch64-apple-darwin; kernel_arch=arm64 ;;
    x86_64) triple=x86_64-apple-darwin; kernel_arch=amd64 ;;
    *) die "unsupported macOS architecture: $arch" ;;
esac
kernel="$root/third_party/sidecars/clash-meta-darwin-$kernel_arch"
[[ ! -L "$kernel" && -f "$kernel" && -s "$kernel" && -x "$kernel" ]] \
    || die 'run make sidecar to obtain the official stable macOS kernel'
/usr/bin/lipo "$kernel" -verify_arch "$arch"
version=$("$kernel" -v)
stable="^Mihomo Meta v[0-9]+\.[0-9]+\.[0-9]+ darwin $kernel_arch([[:space:]]|$)"
[[ $version =~ $stable ]] || die 'expected the official stable macOS kernel from make sidecar'

/usr/bin/python3 -I "$packaging/verge_resources.py" prepare
"$cargo" build --locked --release --target "$triple" --target-dir "$root/target" \
    -p luzeflowd --bin luzeflowd --bin luzeflow-helper

mkdir -p "$sidecar"
work=$(mktemp -d "$sidecar/.preview.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
for binary in luzeflowd luzeflow-helper; do
    case "$binary" in
        luzeflowd) identifier=dev.luzeflow.daemon ;;
        luzeflow-helper) identifier=dev.luzeflow.gateway ;;
    esac
    install -m 755 "$root/target/$triple/release/$binary" "$work/$binary-$triple"
    /usr/bin/codesign --force --sign - --identifier "$identifier" "$work/$binary-$triple"
done
install -m 755 "$kernel" "$work/verge-mihomo-$triple"
if ! /usr/bin/codesign --display "$work/verge-mihomo-$triple" 2>/dev/null; then
    /usr/bin/codesign --sign - "$work/verge-mihomo-$triple"
fi
/usr/bin/codesign --verify --strict "$work/verge-mihomo-$triple"
for binary in luzeflowd luzeflow-helper verge-mihomo; do
    mv -f "$work/$binary-$triple" "$sidecar/$binary-$triple"
done

cd "$fork"
# Native Tauri builds put release directly under the target directory.
unset CARGO_BUILD_TARGET
export CARGO_TARGET_DIR="$fork/target"
"$pnpm" exec tauri build --bundles app --no-sign --runner "$cargo" \
    --config '{"bundle":{"createUpdaterArtifacts":false}}' -- --locked
/usr/bin/python3 -I "$packaging/verge_resources.py" verify-bundle "$app/Contents/Resources/resources"
cmp "$sidecar/verge-mihomo-$triple" "$app/Contents/MacOS/verge-mihomo"
/usr/bin/codesign --force --sign - "$app"
/usr/bin/python3 -I "$packaging/gateway.py" verify-preview
echo "Verified $app"
