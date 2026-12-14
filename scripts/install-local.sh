#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_BASE="${HOME}/.local/share/icons/hicolor"
DBUS_DIR="${HOME}/.local/share/dbus-1/services"

echo "==> Compilando Ferrum Files (release)..."
cargo build --release --manifest-path "${REPO_ROOT}/Cargo.toml" -p ferrum-app

mkdir -p "${BIN_DIR}" "${APP_DIR}" "${DBUS_DIR}" \
    "${ICON_BASE}/512x512/apps" \
    "${ICON_BASE}/256x256/apps" \
    "${ICON_BASE}/128x128/apps" \
    "${ICON_BASE}/64x64/apps" \
    "${ICON_BASE}/48x48/apps"

install -m 755 "${REPO_ROOT}/target/release/ferrum" "${BIN_DIR}/ferrum"
rm -f "${ICON_BASE}/scalable/apps/ferrum-files.svg"
install -m 644 "${REPO_ROOT}/assets/icons/ferrum-files.png" "${ICON_BASE}/512x512/apps/ferrum-files.png"
install -m 644 "${REPO_ROOT}/assets/icons/ferrum-files-256.png" "${ICON_BASE}/256x256/apps/ferrum-files.png"
install -m 644 "${REPO_ROOT}/assets/icons/ferrum-files-128.png" "${ICON_BASE}/128x128/apps/ferrum-files.png"
install -m 644 "${REPO_ROOT}/assets/icons/ferrum-files-64.png" "${ICON_BASE}/64x64/apps/ferrum-files.png"
install -m 644 "${REPO_ROOT}/assets/icons/ferrum-files-48.png" "${ICON_BASE}/48x48/apps/ferrum-files.png"

sed "s|^Exec=ferrum|Exec=${BIN_DIR}/ferrum|" \
    "${REPO_ROOT}/assets/linux/io.github.ferrum_files.FerrumFiles.desktop" \
    > "${APP_DIR}/io.github.ferrum_files.FerrumFiles.desktop"

sed "s|^Exec=.*|Exec=${BIN_DIR}/ferrum|" \
    "${REPO_ROOT}/assets/linux/org.freedesktop.FileManager1.service" \
    > "${DBUS_DIR}/org.freedesktop.FileManager1.service"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${APP_DIR}" || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "==> Instalado en ${BIN_DIR}/ferrum"
echo ""
echo "Para establecerlo como gestor de archivos predeterminado (reemplazando a Dolphin):"
echo "  xdg-mime default io.github.ferrum_files.FerrumFiles.desktop inode/directory"
echo ""
echo "En Hyprland (~/.config/hypr/hyprland.conf):"
echo "  \$fileManager = ~/.local/bin/ferrum"
echo "  bind = \$mainMod, E, exec, \$fileManager"
