# Plan de Desarrollo: Explorador de Archivos Open-Source en Rust (`ferrum-files`)

> [!NOTE]
> **`ferrum-files`** (binario `ferrum`) se usa en este documento como nombre provisional hasta que definas el nombre definitivo del repositorio. Todo el diseño sigue licencia **MIT**, arquitectura multi-crate en **100% Rust** con **`iced`**, y compatibilidad nativa con **Linux (Wayland / Hyprland y X11)**.

---

## 1. Visión y Principios de Diseño

El objetivo es construir un gestor de archivos moderno, minimalista y ultrarrápido (estética inspirada en *RustyFiles* y optimizada para escritorios modernos como Hyprland) capaz de reemplazar a **Dolphin** en el uso diario y distribuirse como proyecto open-source para Linux (AUR y Flatpak).

### Principios Arquitectónicos No Negociables
1. **Zero UI Blocking:** El hilo de interfaz (`iced`) **nunca** ejecuta llamadas bloqueantes de disco, D-Bus, compresión o red. Toda operación pesada corre en workers asíncronos o pools de hilos y reporta progreso por streaming.
2. **VFS-First:** Toda ubicación se representa mediante una URI (`file://`, `archive://`, `sftp://`, `smb://`, `trash://`). La UI y el motor de trabajos operan contra un trait común `VfsBackend`, evitando acoplamiento con el disco local.
3. **Ciudadano Nativo de Linux (FreeDesktop):** Cumplimiento estricto de los estándares XDG (`Base Directory`, `Trash`, `Thumbnail Managing Standard`, `Desktop Entry`, `Icon Theme`, `shared-mime-info`) e integración vía D-Bus (`UDisks2`, `FileManager1`, `Secret Service`).
4. **Teclado primero, ratón fluido:** Toda acción es accesible vía atajos configurables o la paleta de comandos (`Ctrl+K`), manteniendo una experiencia visual limpia y directa con ratón.
5. **Rendimiento predecible a escala:** Abrir directorios de 50,000+ archivos debe mantener 60+ FPS mediante virtualización estricta de listas/cuadrículas y carga incremental.

---

## 2. Stack Tecnológico (Ecosistema Rust)

| Capa | Crate(s) Principal(es) | Rol y Justificación |
| :--- | :--- | :--- |
| **GUI / Render** | `iced` (`0.14.x`) | 100% Rust, acelerado por GPU (`wgpu`/fallback software), render reactivo, decodificación concurrente de imágenes, smart scrollbars y tests headless integrados. |
| **Terminal Embebida** | `iced_term` (`alacritty_terminal`) | Widget nativo de terminal para `iced` sincronizado con el directorio actual (`cwd`). |
| **Runtime Async y CPU** | `tokio`, `rayon`, `tokio-util` | `tokio` para I/O, D-Bus, red y cancelación (`CancellationToken`); `rayon` para ordenamiento paralelo y decodificación CPU-bound de miniaturas. |
| **FS Local y Watcher** | `tokio::fs`, `notify`, `notify-debouncer-mini` | Lectura asíncrona y refresco en tiempo real de directorios sin polling. |
| **Búsqueda y Fuzzy** | `ignore`, `nucleo-matcher` | Recorrido recursivo paralelo (mismo motor que `ripgrep`) + coincidencia difusa ultrarrápida (motor de *Helix*). |
| **Papelera y MIME** | `trash`, `xdg-mime`, `infer`, `freedesktop-icons` | Papelera XDG estándar, detección MIME por extensión y *magic bytes*, resolución de temas de íconos del sistema. |
| **D-Bus y Sistema Linux** | `zbus`, `oo7`, `open`, `directories` | D-Bus puro en Rust para `UDisks2` (USBs/discos) y `org.freedesktop.FileManager1`; `oo7` para credenciales en Keyring/Secret Service; `xdg-open` para abrir archivos. |
| **Portapapeles de Archivos** | `wl-clipboard-rs` + fallback X11 (`x11rb` / `arboard`) | Copiar/cortar/pegar archivos interoperable con otras apps Linux (`text/uri-list` y `x-special/gnome-copied-files`). |
| **Miniaturas y Preview** | `image`, `resvg`, `hayro`, `syntect` | Imágenes raster, SVG, renderizado PDF en Rust puro (`hayro`, sin dependencias C) y resaltado de sintaxis. Miniaturas de video vía `ffmpeg` opcional en subproceso. |
| **Comprimidos (VFS)** | `zip`, `tar`, `flate2`, `zstd`, `xz2`, `sevenz-rust2` | Lectura virtual y extracción/compresión progresiva de ZIP, TAR.* y 7z. |
| **Red (VFS)** | `russh` + `russh-sftp`, `smb2` (o `smb`) | Clientes SFTP y SMB2/3 asíncronos en Rust puro (alternativa `pavao` si se prefiere `libsmbclient`). |
| **Config y Observabilidad** | `serde`, `toml`, `thiserror`, `anyhow`, `tracing` | Configuración tipada con hot-reload, errores estructurados y trazas de rendimiento. |

---

## 3. Arquitectura del Workspace Multi-Crate

Separar el proyecto en crates con dependencias unidireccionales garantiza tiempos de compilación rápidos, pruebas aisladas sin GUI y una arquitectura limpia para contribuidores open-source.

```mermaid
flowchart TD
    APP["ferrum-app (GUI iced + Widgets + MVU)"]
    CFG["ferrum-config (TOML, Temas, Keybinds, Actions)"]
    JOBS["ferrum-jobs (Cola Async, Conflictos, Undo/Redo)"]
    PREV["ferrum-preview (Thumbnails XDG + Quick Look)"]
    SRCH["ferrum-search (Filtro Live + Busqueda Paralela)"]
    SYS["ferrum-sys (UDisks2, D-Bus, Clipboard, Desktop)"]
    VLOC["ferrum-vfs-local (Disco Local + Watcher + Trash)"]
    VARC["ferrum-vfs-archive (ZIP, TAR, 7z)"]
    VNET["ferrum-vfs-net (SFTP, SMB + Keyring)"]
    CORE["ferrum-core (VfsUri, FileEntry, VfsBackend, Errors)"]

    APP --> CFG
    APP --> JOBS
    APP --> PREV
    APP --> SRCH
    APP --> SYS
    APP --> CORE

    JOBS --> CORE
    JOBS --> VLOC
    JOBS --> VARC
    JOBS --> VNET

    PREV --> CORE
    SRCH --> CORE
    SYS --> CORE

    VLOC --> CORE
    VARC --> CORE
    VNET --> CORE
```

### Responsabilidades por Crate

- **`ferrum-core`**
  - Modelo de datos inmutable y ligero (`VfsUri`, `EntryId`, `FileEntry`, `FileKind`, `Permissions`, `SortField`, `SortOrder`, `FilterSpec`).
  - Trait `VfsBackend` (`list_dir_stream`, `stat`, `open_read`, `open_write`, `mkdir`, `rename`, `remove`, `capabilities`).
  - `VfsRouter`: resuelve qué backend atiende cada esquema (`file://`, `archive://`, `sftp://`, `smb://`, `trash://`).
  - Manejo correcto de rutas Linux con bytes no UTF-8 (`OsString` / codificación segura en URI) y enlaces simbólicos (incluyendo detección de ciclos).
- **`ferrum-vfs-local`**
  - Implementación sobre `tokio::fs` y `libc`/`rustix` donde aporte rendimiento (ej. detección de mismo dispositivo `st_dev` para mover instantáneamente con `rename`, o copias optimizadas).
  - Watcher de directorio con `notify-debouncer-mini` emitiendo diffs/eventos ligeros a las pestañas activas.
  - Integración con `trash` para borrado reversible y listado/restauración de `trash://`.
- **`ferrum-vfs-archive`**
  - URIs compuestas tipo `archive:///ruta/al/archivo.zip!/subcarpeta/foto.png`.
  - Caché LRU de índices de archivos comprimidos para navegar carpetas internas instantáneamente sin releer el archivo completo.
  - Creación y extracción progresiva integrada con `ferrum-jobs`.
- **`ferrum-vfs-net`**
  - Pool de sesiones persistentes SFTP (`russh-sftp`) y SMB2/3 (`smb2`/`smb`).
  - Gestión segura de contraseñas y llaves SSH mediante `oo7` (D-Bus Secret Service: GNOME Keyring / KWallet / KeePassXC) y lectura de `~/.ssh/config`.
  - Timeouts estrictos y reconexión automática ante caídas de red.
- **`ferrum-jobs`**
  - Motor de trabajos (`Copy`, `Move`, `Delete`, `Trash`, `Rename`, `Compress`, `Extract`) con cola concurrente configurable.
  - Reporte en tiempo real: archivo actual, bytes/seg, ETA, porcentaje global.
  - Flujo de **resolución de conflictos** interactivo (canal `oneshot` hacia la UI): *Sobrescribir*, *Saltar*, *Renombrar automáticamente*, *Comparar tamaño/fecha* y flag *Aplicar a todos*.
  - Pila **Undo / Redo** con registro de operaciones reversibles (renombres, movimientos, envíos a papelera, copias borrables).
- **`ferrum-sys`**
  - **UDisks2 (`zbus`)**: monitoreo en vivo de volúmenes/particiones, montaje, desmontaje seguro y expulsión (*eject*) de USBs con mensajes claros si un dispositivo está ocupado.
  - **D-Bus `org.freedesktop.FileManager1`**: permite que Firefox, Discord, VS Code o descargas abran `ferrum` resaltando el archivo exacto (`ShowItems`, `ShowFolders`).
  - **Aplicaciones y MIME**: lectura de `.desktop` para menú *"Abrir con..."* y app predeterminada.
  - **Portapapeles de archivos**: soporte nativo Wayland (`wl-clipboard-rs`) y X11 para copiar/cortar rutas entre `ferrum` y otras apps.
  - **Scripts contextuales y terminal externa**: ejecución desacoplada con sustitución segura de argumentos (sin shell injection).
- **`ferrum-preview`**
  - Generador de miniaturas en pool con prioridad (prioriza siempre los ítems actualmente visibles en pantalla y cancela solicitudes fuera del viewport).
  - Caché compatible con el estándar FreeDesktop (`~/.cache/thumbnails/normal` y `large`, hash MD5 de URI `file://`, validación `Thumb::MTime`).
  - Proveedores de vista previa rápida: Imagen, SVG, Código con `syntect`, Texto/Markdown, PDF página-a-página con `hayro`, Propiedades/Metadatos.
- **`ferrum-search`**
  - **Modo 1 (Filtro instantáneo):** filtra la carpeta abierta en <2ms mientras escribes usando `nucleo-matcher`.
  - **Modo 2 (Búsqueda recursiva):** escaneo paralelo con `ignore` enviando resultados en streaming cancelable por nombre, extensión, tamaño o fecha.
- **`ferrum-config`**
  - Carga, validación con defaults seguros y *hot-reload* de `~/.config/ferrum/config.toml`, `themes/*.toml` y `actions.toml`.
  - Soporte para inyectar paletas generadas por herramientas externas (**Matugen**, **Pywal**, **Wallust**) mediante recarga automática al cambiar el archivo de tema.
- **`ferrum-app`**
  - Estado global MVU (`AppState`, `Message`), gestor de pestañas y paneles divididos (`PaneId`, `TabId`).
  - Widgets custom críticos: `VirtualList` y `VirtualGrid`, `BreadcrumbBar`, `CommandPalette`, `PreviewDrawer`, `JobToastStack`, `ContextMenu`.

### Estructura de Directorios del Repositorio

```text
ferrum-files/
├── Cargo.toml                  # Workspace definition + shared dependencies
├── LICENSE                     # MIT
├── README.md
├── CONTRIBUTING.md
├── crates/
│   ├── ferrum-core/
│   ├── ferrum-vfs-local/
│   ├── ferrum-vfs-archive/
│   ├── ferrum-vfs-net/
│   ├── ferrum-jobs/
│   ├── ferrum-sys/
│   ├── ferrum-preview/
│   ├── ferrum-search/
│   ├── ferrum-config/
│   └── ferrum-app/
├── assets/
│   ├── icons/                  # Ícono oficial SVG + fallback MIME icons
│   ├── themes/                 # Temas incluidos (dark, light, catppuccin, gruvbox)
│   └── linux/
│       ├── io.github.user.FerrumFiles.desktop
│       ├── io.github.user.FerrumFiles.metainfo.xml
│       └── org.freedesktop.FileManager1.service
├── packaging/
│   ├── aur/PKGBUILD
│   └── flatpak/io.github.user.FerrumFiles.yml
├── tests/                      # Suites de integración multi-crate
└── docs/
    ├── ARCHITECTURE.md
    ├── CONFIGURATION.md
    └── KEYBINDINGS.md
```

---

## 4. Diseño de Interfaz (UX/UI) y Rendimiento en `iced`

### Disposición Visual Minimalista

```text
+-----------------------------------------------------------------------------------+
| [Tabs: ~/Proyectos  |  ~/Descargas  |  +]                     [Split] [View] [⚙]  |
+--------------+--------------------------------------------------+-----------------+
| LUGARES      | [<] [>] [^]  / home / javo / Proyectos    [🔍]   | VISTA PREVIA    |
|  Inicio      +------------------------+-------------------------+                 |
|  Documentos  | Panel Izquierdo (activo) | Panel Derecho (opc.)  |  [ Miniatura /  |
|  Descargas   | Nombre        Tam  Fec | Nombre         Tam  Fec |    Código /     |
|  Papelera    | 📁 src         --  hoy | 📄 notes.md    4KB  aye |    PDF ]        |
|              | 📄 Cargo.toml  1KB hoy | 🖼️ shot.png   2MB  hoy  |                 |
| MARCADORES   | 📄 README.md   3KB hoy |                         | Tamaño: 2.1 MB  |
|  dotfiles    | ... (virtualizado) ... | ... (virtualizado) ...  | MIME: image/png |
|              |                        |                         | Dim: 1920x1080  |
| DISPOSITIVOS |                        |                         |                 |
|  💾 NVMe 1TB |                        |                         |                 |
|  🔌 USB  ⏏   +------------------------+-------------------------+-----------------+
|              | [>_ Terminal embebida (colapsable, sincronizada con cwd)        x] |
| RED          +--------------------------------------------------------------------+
|  🌐 nas-smb  | 24 elementos (2 sel., 4.2 MB)  |  Copiando 64% (120 MB/s) [Ver]    |
+--------------+--------------------------------------------------------------------+
```

### Detalles Clave de UX
- **Breadcrumbs inteligentes:** Clic en cada segmento navega al instante; `Ctrl+L` o clic en el espacio vacío lo transforma en barra editable con autocompletado de rutas.
- **Paleta de comandos (`Ctrl+K`):** Acceso unificado a acciones (*Dividir panel*, *Cambiar tema*, *Conectar a SFTP*, *Extraer aquí*, *Abrir terminal*, *Mostrar ocultos*, scripts propios) y salto rápido a marcadores/recientes.
- **Quick Look (`Espacio`):** Overlay modal instantáneo sobre el archivo seleccionado (navegable con flechas sin cerrarlo) o panel lateral fijo.
- **Virtualización estricta en `iced`:** Un contenedor scrollable personalizado calcula `first_row` y `last_row` según `viewport_y` y altura de fila, instanciando únicamente ~40-60 widgets visibles (+ pequeño *overscan*) aunque la carpeta tenga 100,000 entradas.
- **Diseño estético para Hyprland:** Soporte nativo para colores con canal alfa (`background_opacity` en el tema) y bordes sutiles, permitiendo aprovechar el *blur* y las esquinas redondeadas del compositor sin romper legibilidad en escritorios sin blur.

---

## 5. Configuración, Temas y Acciones Contextuales

### `~/.config/ferrum/config.toml`
```toml
[general]
startup_path = "~"
show_hidden = false
confirm_delete = true
terminal_command = ["kitty", "--directory", "{dir}"]
theme = "catppuccin-mocha"

[view]
default_mode = "list" # "list" | "grid"
icon_size_grid = 72
folders_first = true
show_preview_pane = false

[thumbnails]
enabled = true
max_file_size_mb = 50
video_thumbnails = true # usa ffmpeg si está disponible en PATH

[keybindings]
command_palette = "ctrl+k"
split_pane = "ctrl+shift+e"
quick_preview = "space"
toggle_terminal = "f4"
focus_path_bar = "ctrl+l"
filter_current = "/"
global_search = "ctrl+f"
new_tab = "ctrl+t"
undo = "ctrl+z"
```

### `~/.config/ferrum/themes/catppuccin-mocha.toml`
```toml
[theme]
name = "Catppuccin Mocha"
background = "#1e1e2e"
background_opacity = 0.90
sidebar_background = "#181825"
surface = "#313244"
accent = "#89b4fa"
text = "#cdd6f4"
text_muted = "#a6adc8"
border = "#45475a"
danger = "#f38ba8"
success = "#a6e3a1"
```

### `~/.config/ferrum/actions.toml` (Acciones Contextuales por Script)
```toml
[[action]]
name = "Abrir en VS Code"
icon = "code"
when_kind = ["dir", "file"]
command = ["code", "{paths}"]

[[action]]
name = "Convertir imagen a WebP"
icon = "image"
when_mime = ["image/png", "image/jpeg"]
command = ["cwebp", "-q", "85", "{path}", "-o", "{stem}.webp"]
notify_on_complete = true
```

---

## 6. Roadmap por Fases e Hitos Verificables

### Fase 0 — Cimientos y Scaffolding (Semana 1)
- [ ] Inicializar workspace Cargo con los crates base (`ferrum-core`, `ferrum-config`, `ferrum-app`).
- [ ] Configurar `rustfmt.toml`, `clippy.toml` (lints estrictos, prohibir `unwrap()` en código de producción) y `tracing`.
- [ ] Levantar ventana mínima en `iced 0.14` verificada en **Wayland (Hyprland)** y **X11**.
- [ ] Pipeline CI en GitHub Actions (`fmt`, `clippy`, `cargo test`, build release Linux).
- **Criterio de aceptación:** `cargo run -p ferrum-app` abre ventana con tema cargado desde TOML en <150ms y CI en verde.

### Fase 1 — MVP Navegable Local (`v0.1.0`) (Semanas 2–4)
- [ ] Implementar `VfsUri`, `FileEntry` y `VfsBackend` en `ferrum-core`.
- [ ] Implementar `ferrum-vfs-local`: lectura asíncrona por streaming, ordenamiento (`rayon`) y watcher en vivo (`notify`).
- [ ] Construir widget `VirtualList` en `ferrum-app`.
- [ ] Implementar navegación (Atrás/Adelante/Arriba), barra de breadcrumbs editable (`Ctrl+L`), sidebar de lugares/marcadores y pestañas múltiples.
- [ ] Selección simple/múltiple (`Ctrl` / `Shift` / teclado), alternar ocultos (`Ctrl+H`), abrir archivos con `xdg-open` y filtro instantáneo en carpeta (`/` con `nucleo-matcher`).
- **Criterio de aceptación:** Abrir una carpeta con 50,000 archivos sin congelar la UI (scroll fluido a 60 FPS), navegar entre pestañas y ver cambios externos reflejados automáticamente.

### Fase 2 — Operaciones de Archivo Seguras y Usabilidad Diaria (`v0.2.0`) (Semanas 5–7)
- [ ] Construir `ferrum-jobs`: copiar, mover, crear carpeta/archivo, renombrar inline (`F2`), borrar permanente y enviar a Papelera FreeDesktop (`trash`).
- [ ] Interfaz de progreso de cola de trabajos (pausar/cancelar) y modal de resolución de conflictos.
- [ ] Pila **Undo / Redo** (`Ctrl+Z` / `Ctrl+Shift+Z`) para operaciones reversibles.
- [ ] Portapapeles interoperable Linux (`text/uri-list` y `x-special/gnome-copied-files`) para copiar/cortar/pegar archivos con otras aplicaciones.
- [ ] Vista dividida (**dual-pane**), paleta de comandos (`Ctrl+K`) y recarga en caliente de `config.toml` + atajos configurables.
- **Criterio de aceptación:** Puedes reemplazar a Dolphin para tareas cotidianas sin riesgo de pérdida silenciosa de datos; copiar en `ferrum` y pegar en Firefox/Discord/Dolphin funciona en Wayland y X11.

### Fase 3 — Experiencia Visual, Miniaturas y Vista Previa (`v0.3.0`) (Semanas 8–10)
- [ ] Construir `VirtualGrid` y cambio instantáneo entre vista lista y cuadrícula.
- [ ] Implementar `ferrum-preview`: caché FreeDesktop (`~/.cache/thumbnails/`), carga priorizada por viewport con cancelación al hacer scroll rápido.
- [ ] Miniaturas de imágenes (`image`), SVG (`resvg`), PDF (`hayro`) y video opcional (`ffmpeg`).
- [ ] Vista previa rápida (`Espacio` + panel lateral): imágenes con zoom, código resaltado (`syntect`), PDF multipágina y metadatos.
- [ ] Resolución de temas de íconos del sistema (`freedesktop-icons`) y motor completo de temas (paletas, transparencia, recarga automática para Matugen/Pywal).
- [ ] Búsqueda recursiva instantánea (`ferrum-search` con `ignore`) con filtros por tipo/tamaño y resultados clicables en streaming.
- **Criterio de aceptación:** Carpeta con 1,000 fotos genera y muestra miniaturas suavemente sin lag de scroll y reutiliza la caché al reabrir.

### Fase 4 — Integración Profunda con Linux y Terminal (`v0.4.0`) (Semanas 11–13)
- [ ] `ferrum-sys`: integración `UDisks2` vía `zbus` (detección hotplug de USBs/discos, barra de espacio usado, montar/desmontar/expulsar con manejo de errores).
- [ ] Servicio D-Bus `org.freedesktop.FileManager1` (implementar `ShowFolders`, `ShowItems`, `ShowItemProperties`) para que otras apps abran y resalten archivos en `ferrum`.
- [ ] Menú contextual *"Abrir con..."* leyendo archivos `.desktop` y gestión de app predeterminada por MIME.
- [ ] Lanzamiento rápido de terminal externa + panel de terminal embebida (`iced_term`) sincronizado con el directorio del panel activo.
- [ ] Motor de acciones contextuales por script (`actions.toml`) con placeholders seguros y notificaciones de finalización.
- **Criterio de aceptación:** Al insertar un USB aparece al instante en el sidebar y se monta/expulsa en un clic; "Mostrar en carpeta" desde el navegador abre `ferrum` con el archivo seleccionado.

### Fase 5 — Backends VFS Avanzados: Comprimidos y Red (`v0.5.0`) (Semanas 14–17)
- [ ] `ferrum-vfs-archive`: navegar `.zip`, `.tar.{gz,zst,xz}` y `.7z` como carpetas de solo lectura + acciones *Extraer aquí / Extraer en...* y *Comprimir...* integradas en `ferrum-jobs`.
- [ ] `ferrum-vfs-net`: soporte `sftp://` (`russh-sftp`, llaves SSH y `~/.ssh/config`) y `smb://` (`smb2`/`smb`).
- [ ] Diálogo "Conectar a servidor", marcadores de red y almacenamiento seguro de credenciales vía `oo7` (Secret Service / Keyring).
- [ ] Transferencias cross-backend transparentes (ej. arrastrar/copiar desde `sftp://` o `archive://` hacia `file://` usando el mismo `JobManager` con progreso y cancelación).
- **Criterio de aceptación:** Navegar un ZIP o servidor SFTP/SMB desde un panel y copiar archivos al otro panel con barra de progreso, pausa y manejo de conflictos.

### Fase 6 — Pulido, Rendimiento y Distribución (`v1.0.0`) (Semanas 18–20)
- [ ] Profiling de memoria y arranque en frío (objetivo: <100ms arranque, <60MB RAM en reposo).
- [ ] Auditoría completa de Drag & Drop (interno entre pestañas/paneles/sidebar + externo Wayland/X11).
- [ ] Suite de tests E2E headless en `iced 0.14` cubriendo flujos críticos.
- [ ] Empaquetado oficial:
  - **AUR:** `PKGBUILD` para `ferrum-files` (compilación desde fuente) y `ferrum-files-bin` (binario precompilado desde GitHub Releases).
  - **Flatpak:** manifiesto listo para Flathub + `metainfo.xml` AppStream + capturas de pantalla.
- [ ] Documentación pública completa (`README`, guía de temas, atajos, `CONTRIBUTING.md`, changelog).
- **Criterio de aceptación:** Instalación limpia en Arch (AUR) y en otra distro vía Flatpak funcionando como gestor predeterminado sin pasos manuales extra.

### Fase 7 — Post-1.0: XDG File Chooser Portal (`v1.1+`)
- [ ] Implementar modo daemon/portal (`org.freedesktop.impl.portal.FileChooser`) sobre `zbus` para que navegadores y apps Wayland/Flatpak usen `ferrum` también en diálogos *"Abrir / Guardar archivo"*.
- [ ] Configuración documentada para `xdg-desktop-portal` (`~/.config/xdg-desktop-portal/hyprland-portals.conf`).

---

## 7. Riesgos Técnicos y Mitigaciones

> [!WARNING]
> **Riesgo 1 — Drag & Drop externo en Wayland con `iced` / `winit`**
> Históricamente `winit 0.30` carecía de soporte completo de `wl_data_device` en Wayland nativo (el soporte de recepción llegó en `winit 0.31+`, mientras que *drag source* hacia otras apps sigue siendo un punto delicado).
> - **Mitigación:** Implementar desde Fase 2 un **DnD interno completo** dentro de `iced` (entre paneles, pestañas, breadcrumbs y sidebar) + **portapapeles de archivos impecable** (`wl-clipboard-rs` con `text/uri-list`). Acompañar la actualización de `iced` a `winit 0.31+` y, si para `v1.0` el *drag source* externo en Wayland sigue bloqueado en upstream, evaluar un puente directo `sctk` o contribuciones a `iced_winit`.

- **Riesgo 2 — Flatpak Sandbox vs. Gestor de Archivos:** Flatpak aísla el sistema de archivos y el `PATH` del host.
  - *Mitigación:* Declarar `--filesystem=host` y permisos D-Bus mínimos (`UDisks2`, `Secret`, `FileManager1`), usar portales XDG para abrir archivos externos y manejar `application/vnd.portal.filetransfer` en drops sandboxed.
- **Riesgo 3 — Bloqueos en rutas lentas o desconectadas (SFTP/SMB/FUSE):** Un `stat()` síncrono en red colgada puede congelar la app.
  - *Mitigación:* Aislar operaciones VFS con timeouts y `CancellationToken`; jamás hacer I/O en `update()` ni `view()`.
- **Riesgo 4 — Permisos elevados (archivos de sistema / `root`):** Ejecutar GUIs completas como `root` es inseguro y falla en Wayland.
  - *Mitigación:* Mostrar claramente errores de permisos (`EACCES`) en `v1.0` y, si se añade edición privilegiada más adelante, hacerlo mediante un helper CLI mínimo invocado vía `pkexec` únicamente para la operación puntual.
- **Riesgo 5 — Rutas Linux no-UTF8 y enlaces simbólicos rotos/circulares:** En Linux cualquier byte excepto `/` y `\0` es válido en un nombre de archivo.
  - *Mitigación:* Almacenar `OsString` / `PathBuf` internamente en `ferrum-vfs-local`, usar representación *lossy* solo para renderizar texto y proteger recorridos recursivos contra ciclos de symlinks por par `(dev, ino)`.

---

## 8. Estrategia de Pruebas y Benchmarks

1. **Pruebas Unitarias (`cargo test`):**
   - `ferrum-core`: parsing de URIs complejas, ordenamiento natural (*natural sort* para `img2.png` antes que `img10.png`), filtros.
   - `ferrum-jobs`: matriz completa de conflictos, cancelación a mitad de copia, Undo/Redo y recuperación tras errores de permisos usando `tempfile`.
   - `ferrum-vfs-archive`: archivos corruptos, protección contra *Zip Slip* (`../` en rutas internas al extraer).
2. **Pruebas de Integración:**
   - Contenedores/fixtures locales para probar `ferrum-vfs-net` contra servidores SFTP/SMB efímeros en CI.
3. **Pruebas UI Headless (`iced 0.14`):**
   - Simular navegación, selección múltiple, paleta de comandos y apertura de pestañas sin requerir servidor gráfico en CI.
4. **Benchmarks (`criterion`):**
   - Escaneo y ordenamiento de 10k y 100k entradas.
   - Latencia de filtro `nucleo-matcher` sobre 50k nombres.
   - Tiempo de generación de 100 miniaturas en paralelo.

---

## 9. Sustitución de Dolphin en Linux / Hyprland

Al completar la **Fase 2 (`v0.2.0`)**, podrás integrarlo como reemplazo real en tu sistema:

1. **Instalar binario y `.desktop`:**
   - Binario en `~/.local/bin/ferrum` (o `/usr/bin/ferrum` vía paquete).
   - Desktop entry en `~/.local/share/applications/ferrum-files.desktop` con `MimeType=inode/directory;`.
2. **Establecer como gestor predeterminado:**
   ```bash
   xdg-mime default ferrum-files.desktop inode/directory
   ```
3. **Activar servicio D-Bus (a partir de Fase 4):**
   - Instalar `org.freedesktop.FileManager1.service` en `~/.local/share/dbus-1/services/` apuntando a `ferrum --dbus-service`.
4. **Atajo en Hyprland (`~/.config/hypr/hyprland.conf`):**
   ```ini
   $fileManager = ferrum
   bind = $mainMod, E, exec, $fileManager
   ```
