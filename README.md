<p align="center">
  <img src="assets/icons/ferrum-files-128.png" width="96" alt="Ferrum Files logo" />
</p>

# Ferrum Files (`ferrum`)

Explorador de archivos moderno, minimalista y ultrarrápido para **Linux (Wayland / Hyprland y X11)** escrito en **100% Rust** con **`iced 0.14`**, diseñado bajo licencia **MIT** como reemplazo open-source de Dolphin.

## Características Principales

- **Interfaz limpia estilo Breeze Dark y sin bloqueos:** barra superior minimalista, íconos vectoriales SVG, menú contextual anclado al cursor y toda operación de disco, compresión, miniaturas, D-Bus y red fuera del hilo gráfico.
- **Tres vistas virtualizadas con zoom en vivo:** **Iconos (Cuadrícula)**, **Compacta** y **Detalles (Lista)** diseñadas para carpetas grandes, con 4 niveles de tamaño (`Peq`, `Med`, `Gde`, `XL`) ajustables desde el menú `⊞ ▾`, `Ctrl + Rueda del ratón` o `Ctrl + +`/`-`/`0`.
- **Selección fluida:** clic simple, doble clic, `Ctrl`/`Shift`, `Ctrl + A` y **selección múltiple por arrastre (cuadro marquee)** manteniendo el clic izquierdo presionado.
- **Productividad:** pestañas, **vista dividida (dual-pane)** (`Ctrl+Shift+E`), breadcrumbs interactivos + edición directa (`Ctrl+L`), **Paleta de Comandos (`Ctrl+K`)**, filtro difuso en tiempo real (`/` con `nucleo-matcher`) y búsqueda recursiva paralela (`Ctrl+F` con `ignore`).
- **Vista previa y miniaturas FreeDesktop:** caché estándar `~/.cache/thumbnails/`, imágenes, SVG (`resvg`), PDF en Rust puro (`hayro`), video opcional (`ffmpeg`) y **Quick Look (`Espacio`)** con resaltado de sintaxis (`syntect`).
- **Operaciones seguras:** cola de trabajos asíncrona con progreso real, pausa/cancelación, resolución interactiva de conflictos, Papelera FreeDesktop (`trash://`) y pila **Deshacer/Rehacer (`Ctrl+Z`)**.
- **Integración nativa con Linux:**
  - Montaje/desmontaje/expulsión de USBs y discos vía **UDisks2 (`zbus`)**.
  - Servicio D-Bus `org.freedesktop.FileManager1` ("Mostrar en carpeta" desde navegadores/IDEs).
  - Portapapeles de archivos interoperable Wayland (`wl-clipboard-rs`) y X11 (`text/uri-list`).
  - Terminal embebida (`F4`, `iced_term`) y lanzamiento de terminal externa.
  - Menú *"Abrir con..."* (`.desktop`) y **acciones contextuales personalizadas** (`actions.toml`).
- **Arquitectura VFS modular:** disco local (`file://`), Papelera (`trash://`), archivos comprimidos navegables como carpetas (`archive://` para ZIP, TAR.*, 7z con protección Zip Slip), **SFTP (`sftp://`)** y **SMB2/3 (`smb://`)** con almacenamiento seguro de credenciales en Keyring (`oo7`).
- **Temas personalizables con recarga en caliente:** **Breeze Dark** (por defecto), Catppuccin Mocha, Gruvbox Dark, Nord y temas TOML propios (compatibles con transparencia/blur en Hyprland).

## Compilación y Ejecución

```bash
git clone https://github.com/javoJPG/FerrumFiles.git
cd FerrumFiles

# Ejecutar en modo desarrollo
cargo run -p ferrum-app

# Ejecutar abriendo una carpeta y tema específicos
cargo run -p ferrum-app -- ~/Documentos --theme breeze-dark

# Ejecutar toda la suite de pruebas
cargo test --workspace

# Instalar en ~/.local/bin y registrar el .desktop
./scripts/install-local.sh
```

## Reemplazar a Dolphin en Linux / Hyprland

```bash
xdg-mime default io.github.ferrum_files.FerrumFiles.desktop inode/directory
```

En `~/.config/hypr/hyprland.conf`:
```ini
$fileManager = ferrum
bind = $mainMod, E, exec, $fileManager
```

## Documentación

- [Plan de Desarrollo Completo](docs/PLAN.md)
- [Arquitectura del Workspace](docs/ARCHITECTURE.md)
- [Guía de Configuración, Temas y Acciones](docs/CONFIGURATION.md)
- [Guía para Contribuidores](CONTRIBUTING.md)

## Licencia

Distribuido bajo licencia [MIT](LICENSE).
