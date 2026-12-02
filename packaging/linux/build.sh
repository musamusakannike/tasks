#!/usr/bin/env bash
set -euo pipefail

# Package Codiac Tasks for Linux x86_64 as both a .tar.gz portable archive and a .deb package.
# Usage: packaging/linux/build.sh <binary_path> <version> [output_dir]

BINARY_PATH="${1:?Usage: build.sh <binary_path> <version> [output_dir]}"
VERSION="${2:?Usage: build.sh <binary_path> <version> [output_dir]}"
VERSION="${VERSION#v}"
OUT_DIR="${3:-dist}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"
ICON_SRC="${ROOT_DIR}/packaging/macos/icon.png"

TAR_NAME="Codiac-Tasks-${VERSION}-linux-x86_64.tar.gz"
DEB_NAME="Codiac-Tasks-${VERSION}-linux-x86_64.deb"

mkdir -p "${OUT_DIR}"
rm -f "${OUT_DIR}/${TAR_NAME}" "${OUT_DIR}/${DEB_NAME}"

# 1. Portable .tar.gz archive
TAR_STAGE="$(mktemp -d)"
BUNDLE_DIR="${TAR_STAGE}/codiac-tasks-${VERSION}-linux-x86_64"
mkdir -p "${BUNDLE_DIR}"
cp "${BINARY_PATH}" "${BUNDLE_DIR}/codiac-tasks"
chmod +x "${BUNDLE_DIR}/codiac-tasks"
cp "${SCRIPT_DIR}/codiac-tasks.desktop" "${BUNDLE_DIR}/codiac-tasks.desktop"
cp "${ICON_SRC}" "${BUNDLE_DIR}/codiac-tasks.png"
cp "${ROOT_DIR}/README.md" "${BUNDLE_DIR}/README.md"

cat > "${BUNDLE_DIR}/install.sh" << 'INSTALL_EOF'
#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mkdir -p "${HOME}/.local/bin" "${HOME}/.local/share/applications" "${HOME}/.local/share/icons/hicolor/256x256/apps"
install -m 755 "${SCRIPT_DIR}/codiac-tasks" "${HOME}/.local/bin/codiac-tasks"
install -m 644 "${SCRIPT_DIR}/codiac-tasks.desktop" "${HOME}/.local/share/applications/codiac-tasks.desktop"
install -m 644 "${SCRIPT_DIR}/codiac-tasks.png" "${HOME}/.local/share/icons/hicolor/256x256/apps/codiac-tasks.png"
echo "Installed Codiac Tasks to ~/.local/bin/codiac-tasks"
INSTALL_EOF
chmod +x "${BUNDLE_DIR}/install.sh"

tar -C "${TAR_STAGE}" -czf "${OUT_DIR}/${TAR_NAME}" "codiac-tasks-${VERSION}-linux-x86_64"
rm -rf "${TAR_STAGE}"

# 2. Debian/Ubuntu .deb package
if command -v dpkg-deb >/dev/null 2>&1; then
    DEB_STAGE="$(mktemp -d)"
    mkdir -p \
        "${DEB_STAGE}/DEBIAN" \
        "${DEB_STAGE}/usr/bin" \
        "${DEB_STAGE}/usr/share/applications" \
        "${DEB_STAGE}/usr/share/icons/hicolor/256x256/apps"

    install -m 755 "${BINARY_PATH}" "${DEB_STAGE}/usr/bin/codiac-tasks"
    install -m 644 "${SCRIPT_DIR}/codiac-tasks.desktop" "${DEB_STAGE}/usr/share/applications/codiac-tasks.desktop"
    install -m 644 "${ICON_SRC}" "${DEB_STAGE}/usr/share/icons/hicolor/256x256/apps/codiac-tasks.png"

    cat > "${DEB_STAGE}/DEBIAN/control" << CONTROL_EOF
Package: codiac-tasks
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: Codiac <codiac@users.noreply.github.com>
Depends: libc6, libfontconfig1, libxkbcommon0
Description: Lightweight, local-first, gamified productivity desktop app
 Codiac Tasks combines fast keyboard-first task management with an
 append-only XP ledger, cosmic ranks, streaks, daily quests, achievements,
 and a Pomodoro focus timer. Built in pure Rust + Slint.
CONTROL_EOF

    dpkg-deb --build --root-owner-group "${DEB_STAGE}" "${OUT_DIR}/${DEB_NAME}"
    rm -rf "${DEB_STAGE}"
fi

echo "Built Linux artifacts in ${OUT_DIR}:"
ls -lh "${OUT_DIR}/${TAR_NAME}" "${OUT_DIR}/${DEB_NAME}"
