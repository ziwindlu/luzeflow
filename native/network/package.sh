#!/bin/bash
set -euo pipefail
app=$1
stage=$2
sources=$(cd "$(dirname "$0")" && pwd)
daemon="$app/Contents/MacOS/luzeflowd"
kernel="$app/Contents/MacOS/clash-meta"
label=dev.luzeflow.network
payload="$stage/root"
helpers="$payload/Library/PrivilegedHelperTools"
package="$app/Contents/Resources/Luzeflow Network Helper.pkg"
install -d -m 755 "$helpers" "$payload/Library/LaunchDaemons" "$stage/scripts"
/usr/bin/codesign --force --sign - --options runtime --identifier dev.luzeflow.daemon "$daemon"
digest=$(/usr/bin/codesign -d --verbose=4 "$daemon" 2>&1 | sed -n 's/^CDHash=//p')
[[ "$digest" =~ ^[[:xdigit:]]{40}$ ]]
requirement="cdhash H\\\"$digest\\\""
/usr/bin/xcrun clang -fobjc-arc -fblocks -Wall -Wextra -Werror -mmacosx-version-min=12.0 \
    "-DLF_DAEMON_REQUIREMENT=\"$requirement\"" \
    "$sources/Helper.m" "$sources/ProxySettings.m" "$sources/Tunnel.m" \
    -framework Foundation -framework Security -framework SystemConfiguration -o "$helpers/$label"
/usr/bin/codesign --force --sign - --options runtime --identifier "$label" "$helpers/$label"
install -m 755 "$kernel" "$helpers/$label-clash-meta"
install -m 644 "$sources/$label.plist" "$payload/Library/LaunchDaemons/$label.plist"
install -m 755 "$sources/installer/preinstall" "$sources/installer/postinstall" "$stage/scripts/"
/usr/bin/plutil -lint "$payload/Library/LaunchDaemons/$label.plist"
/usr/bin/pkgbuild --identifier "$label.pkg" --version "0.1.0" --ownership recommended \
    --root "$payload" --scripts "$stage/scripts" --install-location / "$package"
/usr/bin/codesign --force --sign - "$app"
/usr/bin/codesign --verify --deep --strict "$app"
