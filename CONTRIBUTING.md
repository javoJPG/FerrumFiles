# Contribuir a Ferrum Files

¡Gracias por tu interés en contribuir a **Ferrum Files**!

## Requisitos de Desarrollo (Linux)

- Rust estable (`rustup` / edición 2024)
- Librerías de desarrollo Wayland/X11/fuentes (`wayland`, `libxkbcommon`, `fontconfig`, `freetype2`, `pkg-config`, `xz`)
- Opcional: `ffmpeg` para pruebas de miniaturas de video

## Flujo de Trabajo

1. Crea una rama descriptiva desde `main`.
2. Mantén los cambios acotados al crate correspondiente (evita poner lógica de I/O o VFS dentro de `ferrum-app`).
3. Antes de abrir un Pull Request, asegúrate de pasar las tres verificaciones del CI:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets
   cargo test --workspace
   ```

## Reglas de Código

- Nunca ejecutar I/O bloqueante en el hilo de UI de `iced`.
- No usar `.unwrap()` / `.expect()` en código de producción (está marcado como advertencia en el workspace).
- Cualquier cambio en extracción de archivos debe validar rutas contra *Zip Slip* mediante `ferrum_vfs_archive::sanitize_archive_path`.
