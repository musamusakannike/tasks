#!/usr/bin/env bash
set -euo pipefail

# Assemble "Codiac Tasks.app", ad-hoc sign it, and produce both a .dmg and .zip.
# Usage: packaging/macos/build.sh <binary_path> <version> [output_dir]

BINARY_PATH="${1:?Usage: build.sh <binary_path> <version> [output_dir]}"
VERSION="${2:?Usage: build.sh <binary_path> <version> [output_dir]}"
VERSION="${VERSION#v}"
OUT_DIR="${3:-dist}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_NAME="Codiac Tasks.app"
APP_DIR="${OUT_DIR}/${APP_NAME}"
DMG_NAME="Codiac-Tasks-${VERSION}-macos-universal.dmg"
ZIP_NAME="Codiac-Tasks-${VERSION}-macos-universal.zip"

rm -rf "${APP_DIR}" "${OUT_DIR}/${DMG_NAME}" "${OUT_DIR}/${ZIP_NAME}"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"

# 1. Copy universal binary
cp "${BINARY_PATH}" "${APP_DIR}/Contents/MacOS/codiac-tasks"
chmod +x "${APP_DIR}/Contents/MacOS/codiac-tasks"

# 2. Populate Info.plist
sed "s/__VERSION__/${VERSION}/g" "${SCRIPT_DIR}/Info.plist" > "${APP_DIR}/Contents/Info.plist"

# 3. Copy icon (regenerate from icon.png via iconutil on macOS if available)
if command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1 && [ -f "${SCRIPT_DIR}/icon.png" ]; then
    ICONSET_DIR="$(mktemp -d)/icon.iconset"
    mkdir -p "${ICONSET_DIR}"
    for sz in 16 32 128 256 512; do
        sips -z "${sz}" "${sz}" "${SCRIPT_DIR}/icon.png" --out "${ICONSET_DIR}/icon_${sz}x${sz}.png" >/dev/null
        sz2=$((sz * 2))
        sips -z "${sz2}" "${sz2}" "${SCRIPT_DIR}/icon.png" --out "${ICONSET_DIR}/icon_${sz}x${sz}@2x.png" >/dev/null
    done
    iconutil -c icns "${ICONSET_DIR}" -o "${APP_DIR}/Contents/Resources/icon.icns"
    rm -rf "$(dirname "${ICONSET_DIR}")"
else
    cp "${SCRIPT_DIR}/icon.icns" "${APP_DIR}/Contents/Resources/icon.icns"
fi

# 4. Sign the app bundle
if [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
    echo "Signing with Developer ID: ${APPLE_SIGNING_IDENTITY}"
    codesign --force --deep --options runtime --timestamp \
        --sign "${APPLE_SIGNING_IDENTITY}" "${APP_DIR}"
else
    echo "Ad-hoc signing ${APP_DIR}..."
    codesign --force --deep --sign - "${APP_DIR}"
fi

# 5. Create .zip archive
(cd "${OUT_DIR}" && ditto -c -k --sequesterRsrc --keepParent "${APP_NAME}" "${ZIP_NAME}")

# 6. Create .dmg with Applications symlink
DMG_STAGING="$(mktemp -d)"
cp -R "${APP_DIR}" "${DMG_STAGING}/${APP_NAME}"
ln -s /Applications "${DMG_STAGING}/Applications"

hdiutil create \
    -volname "Codiac Tasks ${VERSION}" \
    -srcfolder "${DMG_STAGING}" \
    -ov \
    -format UDZO \
    "${OUT_DIR}/${DMG_NAME}"

rm -rf "${DMG_STAGING}"

# --- Optional Notarization Hook (requires Apple Developer account secrets) ---
# if [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ] && [ -n "${APPLE_APP_SPECIFIC_PASSWORD:-}" ]; then
#     xcrun notarytool submit "${OUT_DIR}/${DMG_NAME}" \
#         --apple-id "${APPLE_ID}" \
#         --team-id "${APPLE_TEAM_ID}" \
#         --password "${APPLE_APP_SPECIFIC_PASSWORD}" \
#         --wait
#     xcrun stapler staple "${OUT_DIR}/${DMG_NAME}"
# fi

echo "Built artifacts in ${OUT_DIR}:"
ls -lh "${OUT_DIR}/${DMG_NAME}" "${OUT_DIR}/${ZIP_NAME}"
