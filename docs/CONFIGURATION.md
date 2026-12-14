# Configuración, Temas y Acciones Contextuales

Todos los archivos de configuración se cargan desde `~/.config/ferrum/` (o `$XDG_CONFIG_HOME/ferrum/`) y se recargan automáticamente en caliente al guardarlos.

## 1. `~/.config/ferrum/config.toml`

```toml
[general]
startup_path = "~"
show_hidden = false
confirm_delete = true
terminal_command = ["kitty", "--directory", "{dir}"]
theme = "catppuccin-mocha"

[view]
default_mode = "list" # "list" | "grid"
icon_size_grid = 76
folders_first = true
natural_sort = true
default_sort_field = "name" # "name" | "size" | "modified" | "kind"
default_sort_order = "ascending" # "ascending" | "descending"
show_preview_pane = false
show_sidebar = true
sidebar_width = 220.0

[thumbnails]
enabled = true
max_file_size_mb = 50
video_thumbnails = true
pdf_thumbnails = true

[keybindings]
command_palette = "ctrl+k"
split_pane = "ctrl+shift+e"
quick_preview = "space"
toggle_terminal = "f4"
focus_path_bar = "ctrl+l"
filter_current = "/"
global_search = "ctrl+f"
new_tab = "ctrl+t"
close_tab = "ctrl+w"
toggle_hidden = "ctrl+h"
undo = "ctrl+z"
redo = "ctrl+shift+z"
copy = "ctrl+c"
cut = "ctrl+x"
paste = "ctrl+v"
rename = "f2"
trash = "delete"
new_folder = "ctrl+shift+n"
```

## 2. Temas Personalizados (`~/.config/ferrum/themes/<nombre>.toml`)

Puedes crear cualquier archivo TOML en `~/.config/ferrum/themes/` (o apuntar ahí una plantilla de **Matugen** / **Pywal**):

```toml
[theme]
name = "mi-tema"
background = "#1e1e2e"
background_opacity = 0.88
sidebar_background = "#181825"
surface = "#313244"
surface_hover = "#45475a"
accent = "#89b4fa"
text = "#cdd6f4"
text_muted = "#a6adc8"
border = "#45475a"
danger = "#f38ba8"
success = "#a6e3a1"
warning = "#f9e2af"
```

## 3. Acciones Contextuales por Script (`~/.config/ferrum/actions.toml`)

Los comandos se ejecutan directamente sin pasar por un shell (`/bin/sh`), evitando inyecciones por nombres de archivo con espacios o símbolos.

Placeholders soportados: `{path}`, `{paths}`, `{dir}`, `{name}`, `{stem}`.

```toml
[[action]]
name = "Abrir en VS Code"
when_kind = ["dir", "file"]
command = ["code", "{paths}"]

[[action]]
name = "Convertir a WebP"
when_mime = ["image/png", "image/jpeg"]
command = ["cwebp", "-q", "85", "{path}", "-o", "{stem}.webp"]
notify_on_complete = true
```
