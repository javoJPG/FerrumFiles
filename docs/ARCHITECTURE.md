# Arquitectura del Workspace (`ferrum-files`)

El proyecto sigue una arquitectura **multi-crate** en Rust con dependencias estrictamente unidireccionales hacia `ferrum-core`:

| Crate | Responsabilidad |
| :--- | :--- |
| `ferrum-core` | Tipos de dominio (`VfsUri`, `FileEntry`, `Selection`, `NavHistory`, `SortSpec`), ordenación natural (`natural_cmp`) y trait `VfsBackend` + `VfsRouter`. |
| `ferrum-vfs-local` | Backend local POSIX (`LocalVfs`), papelera FreeDesktop (`TrashVfs` para `trash://`) y watcher en tiempo real con debounce (`DirWatcher` vía `notify`). |
| `ferrum-vfs-archive` | Backend virtual `archive://` para ZIP, TAR (sin compresión, gz, zst, xz) y 7z con caché LRU, extracción segura anti Zip Slip y compresión. |
| `ferrum-vfs-net` | Backends de red `sftp://` (`russh-sftp`) y `smb://` (`smb2`), más gestor de credenciales sobre Secret Service (`oo7`). |
| `ferrum-jobs` | Motor asíncrono `JobManager` con transferencias cross-VFS, progreso/velocidad, pausa/cancelación, resolución interactiva de conflictos y pila `UndoStack`. |
| `ferrum-sys` | Integración nativa Linux: `UDisks2` vía `zbus`, servicio D-Bus `org.freedesktop.FileManager1`, `.desktop` ("Abrir con"), portapapeles `text/uri-list` Wayland/X11, íconos y lanzador de terminal/scripts. |
| `ferrum-preview` | Caché FreeDesktop de miniaturas (`~/.cache/thumbnails/`) y vista previa rápida (imágenes, SVG, PDF vía `hayro`, resaltado de código vía `syntect`, video vía `ffmpeg` opcional). |
| `ferrum-search` | Filtro difuso en memoria (`nucleo-matcher`) y buscador recursivo paralelo cancelable (`ignore`). |
| `ferrum-config` | Esquema `config.toml`, cargador de temas con opacidad, parser de `KeyChord`, acciones contextuales `actions.toml` y hot-reload. |
| `ferrum-app` | Aplicación GUI en `iced 0.14` (MVU: `state`, `message`, `update`, `subscriptions`, `view/*`), terminal embebida `iced_term` y tests headless. |
