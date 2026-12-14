#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_DIR="${HOME}/.local/share/icons/hicolor/scalable/apps"

echo "==> Compilando Ferrum Files (release)..."
cargo build --release --manifest-path "${REPO_ROOT}/Cargo.toml" -p ferrum-app

mkdir -p "${BIN_DIR}" "${APP_DIR}" "${ICON_DIR}"
install -m 755 "${REPO_ROOT}/target/release/ferrum" "${BIN_DIR}/ferrum"
install -m 644 "${REPO_ROOT}/assets/icons/ferrum-files.svg" "${ICON_DIR}/ferrum-files.svg"

sed "s|^Exec=ferrum|Exec=${BIN_DIR}/ferrum|" \
    "${REPO_ROOT}/assets/linux/io.github.ferrum_files.FerrumFiles.desktop" \
    > "${APP_DIR}/io.github.ferrum_files.FerrumFiles.desktop"

echo "==> Instalado en ${BIN_DIR}/ferrum"
echo ""
echo "Para establecerlo como gestor de archivos predeterminado (reemplazando a Dolphin):"
echo "  xdg-mime default io.github.ferrum_files.FerrumFiles.desktop inode/directory"
echo ""
echo "En Hyprland (~/.config/hypr/hyprland.conf):"
echo "  \$fileManager = ferrum"
echo "  bind = \$mainMod, E, exec, \$fileManager"
