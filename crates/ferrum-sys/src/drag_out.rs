use ferrum_core::{FerrumError, Result};
use std::path::PathBuf;
use std::process::{Command, Stdio};

const GTK4_DRAG_SCRIPT: &str = r#"
import os
import sys
import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, GLib, Gtk

paths = [os.path.abspath(p) for p in sys.argv[1:] if os.path.exists(p)]
if not paths:
    sys.exit(0)

CSS = b"""
window.ferrum-drag-win {
    background-color: #232629;
    border: 1.5px solid #3daee9;
    border-radius: 10px;
}
.ferrum-drag-title {
    color: #eff0f1;
    font-weight: 600;
    font-size: 13px;
}
.ferrum-drag-sub {
    color: #9da5b0;
    font-size: 11px;
}
button.ferrum-drag-close {
    background: transparent;
    border: none;
    color: #9da5b0;
    padding: 2px 6px;
    min-width: 22px;
    min-height: 22px;
    border-radius: 5px;
}
button.ferrum-drag-close:hover {
    background-color: #31363b;
    color: #eff0f1;
}
"""


class FerrumDragApp(Gtk.Application):
    def __init__(self):
        super().__init__(
            application_id="ferrum-drag-helper",
            flags=Gio.ApplicationFlags.NON_UNIQUE,
        )
        self.dragging = False

    def do_activate(self):
        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        display = Gdk.Display.get_default()
        if display is not None:
            Gtk.StyleContext.add_provider_for_display(
                display, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
            )

        win = Gtk.ApplicationWindow(application=self)
        win.set_title("Arrastrar archivos — Ferrum Files")
        win.set_decorated(False)
        win.set_resizable(False)
        win.add_css_class("ferrum-drag-win")

        count = len(paths)
        if count == 1:
            name = os.path.basename(paths[0]) or paths[0]
            if len(name) > 30:
                name = name[:29] + "…"
            title_str = name
        else:
            title_str = f"{count} elementos"

        outer = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        outer.set_margin_top(10)
        outer.set_margin_bottom(10)
        outer.set_margin_start(14)
        outer.set_margin_end(10)

        icon = Gtk.Image.new_from_icon_name(
            "folder" if count == 1 and os.path.isdir(paths[0]) else "text-x-generic"
        )
        icon.set_pixel_size(28)

        text_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        lbl_title = Gtk.Label(label=title_str, xalign=0.0)
        lbl_title.add_css_class("ferrum-drag-title")
        lbl_sub = Gtk.Label(label="Arrastra a otra app · Ctrl+V ya listo", xalign=0.0)
        lbl_sub.add_css_class("ferrum-drag-sub")
        text_box.append(lbl_title)
        text_box.append(lbl_sub)

        close_btn = Gtk.Button(label="×")
        close_btn.add_css_class("ferrum-drag-close")
        close_btn.connect("clicked", lambda *_: self.quit())

        outer.append(icon)
        outer.append(text_box)
        outer.append(close_btn)
        win.set_child(outer)

        gfiles = [Gio.File.new_for_path(p) for p in paths]
        drag_source = Gtk.DragSource()
        drag_source.set_actions(Gdk.DragAction.COPY | Gdk.DragAction.MOVE)

        def on_prepare(_src, _x, _y):
            file_list = Gdk.FileList.new_from_list(gfiles)
            return Gdk.ContentProvider.new_for_value(file_list)

        def on_begin(_src, _drag):
            self.dragging = True

        def on_end(_src, _drag, _delete_data):
            self.dragging = False
            self.quit()

        drag_source.connect("prepare", on_prepare)
        drag_source.connect("drag-begin", on_begin)
        drag_source.connect("drag-end", on_end)
        outer.add_controller(drag_source)

        key_ctrl = Gtk.EventControllerKey()

        def on_key(_ctrl, keyval, _keycode, _state):
            if keyval == Gdk.KEY_Escape:
                self.quit()
                return True
            return False

        key_ctrl.connect("key-pressed", on_key)
        win.add_controller(key_ctrl)

        def on_timeout():
            if not self.dragging:
                self.quit()
                return False
            return True

        GLib.timeout_add_seconds(35, on_timeout)
        win.present()


FerrumDragApp().run([])
"#;

/// Launch a compact native Wayland/X11 GTK4 floating drag-out chip (`GdkFileList` / `text/uri-list`)
/// so the user can drop selected local files directly into any external Linux app (Firefox, Discord,
/// Telegram, VS Code, OBS, GIMP, etc.). Falls back to `dragon-drop` / `ripdrag` if installed.
pub fn spawn_external_drag_helper(paths: &[PathBuf]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }

    // Prefer system Python3 with PyGObject GTK4 (avoids conda/venv python without `gi`).
    let python_candidates = ["/usr/bin/python3", "python3"];
    for py in python_candidates {
        if Command::new(py)
            .arg("-c")
            .arg(GTK4_DRAG_SCRIPT)
            .args(paths)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }

    // Fallback to standalone drag-out utilities if present on the user's system.
    for tool in ["dragon-drop", "dragon", "ripdrag"] {
        if Command::new(tool)
            .args(["--and-exit", "--all"])
            .args(paths)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }

    Err(FerrumError::System(
        "No se encontró GTK4 (python-gobject) ni dragon-drop para arrastrar hacia apps externas"
            .to_string(),
    ))
}
