use ferrum_core::{FileEntry, FileKind};
use iced::widget::svg;
use iced::{Color, Length};
use std::sync::OnceLock;

macro_rules! cached_svg {
    ($fn_name:ident, $data:expr) => {
        pub fn $fn_name() -> svg::Handle {
            static HANDLE: OnceLock<svg::Handle> = OnceLock::new();
            HANDLE
                .get_or_init(|| svg::Handle::from_memory($data.as_bytes()))
                .clone()
        }
    };
}

// ── Toolbar & UI Chrome Monochrome SVGs ───────────────────────────────
cached_svg!(
    chevron_left,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>"##
);

cached_svg!(
    chevron_right,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 18 15 12 9 6"/></svg>"##
);

cached_svg!(
    chevron_down,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 12 15 18 9"/></svg>"##
);

cached_svg!(
    view_grid,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/></svg>"##
);

cached_svg!(
    view_compact,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="4" height="4" rx="1"/><line x1="10" y1="6" x2="21" y2="6"/><rect x="3" y="10" width="4" height="4" rx="1"/><line x1="10" y1="12" x2="21" y2="12"/><rect x="3" y="16" width="4" height="4" rx="1"/><line x1="10" y1="18" x2="21" y2="18"/></svg>"##
);

cached_svg!(
    view_list,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" y1="6" x2="20" y2="6"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="18" x2="20" y2="18"/></svg>"##
);

cached_svg!(
    split_pane,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><line x1="12" y1="4" x2="12" y2="20"/></svg>"##
);

cached_svg!(
    search,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><line x1="20" y1="20" x2="16.2" y2="16.2"/></svg>"##
);

cached_svg!(
    hamburger,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><line x1="4" y1="6" x2="20" y2="6"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="18" x2="20" y2="18"/></svg>"##
);

// ── Sidebar Monochrome Icons ──────────────────────────────────────────
cached_svg!(
    home,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 10.5L12 3l9 7.5"/><path d="M5 9.5V20h14V9.5"/><path d="M9.5 20v-6h5v6"/></svg>"##
);

cached_svg!(
    desktop,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="13" rx="2"/><line x1="8" y1="21" x2="16" y2="21"/><line x1="12" y1="17" x2="12" y2="21"/></svg>"##
);

cached_svg!(
    documents,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><polyline points="14 3 14 8 19 8"/><line x1="9" y1="13" x2="15" y2="13"/><line x1="9" y1="17" x2="13" y2="17"/></svg>"##
);

cached_svg!(
    downloads,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11"/><polyline points="7 11 12 16 17 11"/><path d="M4 19h16"/></svg>"##
);

cached_svg!(
    music,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V6l11-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/></svg>"##
);

cached_svg!(
    pictures,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9.5" r="1.5"/><path d="M21 16l-5-5-4 4-2.5-2.5L3 19"/></svg>"##
);

cached_svg!(
    videos,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><line x1="7" y1="4" x2="7" y2="20"/><line x1="17" y1="4" x2="17" y2="20"/><line x1="3" y1="9" x2="7" y2="9"/><line x1="3" y1="15" x2="7" y2="15"/><line x1="17" y1="9" x2="21" y2="9"/><line x1="17" y1="15" x2="21" y2="15"/></svg>"##
);

cached_svg!(
    trash,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 6 20 6"/><path d="M9 6V4h6v2"/><path d="M6 6l1 14a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-14"/><line x1="10" y1="11" x2="10" y2="17"/><line x1="14" y1="11" x2="14" y2="17"/></svg>"##
);

cached_svg!(
    network,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><line x1="3" y1="12" x2="21" y2="12"/><path d="M12 3a14 14 0 0 1 0 18a14 14 0 0 1 0-18z"/></svg>"##
);

cached_svg!(
    bookmark,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4h12v17l-6-4-6 4z"/></svg>"##
);

cached_svg!(
    drive,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="6" width="18" height="12" rx="2"/><line x1="3" y1="14" x2="21" y2="14"/><circle cx="17" cy="16" r="0.8" fill="currentColor"/></svg>"##
);

cached_svg!(
    eject,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 5 5 14 19 14"/><line x1="5" y1="18" x2="19" y2="18"/></svg>"##
);

// ── Colored Breeze-Style Content Icons (Folders & File Types) ─────────
cached_svg!(
    folder_breeze,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <path d="M6 12 C6 9.8 7.8 8 10 8 L26 8 L31 14 L54 14 C56.2 14 58 15.8 58 18 L58 26 L6 26 Z" fill="#237fb8"/>
  <path d="M6 21 L25 21 L30 16 L58 16 L58 52 C58 54.2 56.2 56 54 56 L10 56 C7.8 56 6 54.2 6 52 Z" fill="#3daee9"/>
  <rect x="6" y="53" width="52" height="3" rx="1.5" fill="#2276a8" opacity="0.55"/>
</svg>"##
);

cached_svg!(
    folder_symlink,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <path d="M6 12 C6 9.8 7.8 8 10 8 L26 8 L31 14 L54 14 C56.2 14 58 15.8 58 18 L58 26 L6 26 Z" fill="#237fb8"/>
  <path d="M6 21 L25 21 L30 16 L58 16 L58 52 C58 54.2 56.2 56 54 56 L10 56 C7.8 56 6 54.2 6 52 Z" fill="#3daee9"/>
  <circle cx="48" cy="46" r="10" fill="#1d2125" stroke="#3daee9" stroke-width="2"/>
  <path d="M44 49 L52 41 M46 41 L52 41 L52 47" stroke="#eff0f1" stroke-width="2.2" fill="none" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##
);

cached_svg!(
    file_generic,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <path d="M14 6 L40 6 L52 18 L52 56 C52 57.7 50.7 59 49 59 L14 59 C12.3 59 11 57.7 11 56 L11 9 C11 7.3 12.3 6 14 6 Z" fill="#3b424c" stroke="#5c6673" stroke-width="1.5"/>
  <path d="M40 6 L40 18 L52 18 Z" fill="#636e7b"/>
</svg>"##
);

cached_svg!(
    file_text,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <path d="M14 6 L40 6 L52 18 L52 56 C52 57.7 50.7 59 49 59 L14 59 C12.3 59 11 57.7 11 56 L11 9 C11 7.3 12.3 6 14 6 Z" fill="#2f353d" stroke="#5b6673" stroke-width="1.5"/>
  <path d="M40 6 L40 18 L52 18 Z" fill="#5b6673"/>
  <line x1="18" y1="28" x2="45" y2="28" stroke="#bdc3c7" stroke-width="2.5" stroke-linecap="round"/>
  <line x1="18" y1="36" x2="45" y2="36" stroke="#bdc3c7" stroke-width="2.5" stroke-linecap="round"/>
  <line x1="18" y1="44" x2="36" y2="44" stroke="#8b949e" stroke-width="2.5" stroke-linecap="round"/>
</svg>"##
);

cached_svg!(
    file_code,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <path d="M14 6 L40 6 L52 18 L52 56 C52 57.7 50.7 59 49 59 L14 59 C12.3 59 11 57.7 11 56 L11 9 C11 7.3 12.3 6 14 6 Z" fill="#232c36" stroke="#3daee9" stroke-width="1.6"/>
  <path d="M40 6 L40 18 L52 18 Z" fill="#3daee9"/>
  <polyline points="26 32 19 38 26 44" fill="none" stroke="#3daee9" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"/>
  <polyline points="38 32 45 38 38 44" fill="none" stroke="#3daee9" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"/>
  <line x1="34" y1="30" x2="30" y2="46" stroke="#9be0ff" stroke-width="2.4" stroke-linecap="round"/>
</svg>"##
);

cached_svg!(
    file_image,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect x="8" y="12" width="48" height="40" rx="5" fill="#26333d" stroke="#2ecc71" stroke-width="1.8"/>
  <circle cx="22" cy="24" r="4.5" fill="#f1c40f"/>
  <path d="M12 48 L26 33 L36 42 L43 35 L52 48 Z" fill="#2ecc71"/>
</svg>"##
);

cached_svg!(
    file_video,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect x="8" y="12" width="48" height="40" rx="5" fill="#2b2438" stroke="#9b59b6" stroke-width="1.8"/>
  <polygon points="27 23 27 41 43 32" fill="#bb86fc"/>
</svg>"##
);

cached_svg!(
    file_audio,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect x="10" y="10" width="44" height="44" rx="7" fill="#243330" stroke="#1abc9c" stroke-width="1.8"/>
  <path d="M27 42 V22 L43 19 V39" fill="none" stroke="#1abc9c" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="23" cy="42" r="4.5" fill="#1abc9c"/>
  <circle cx="39" cy="39" r="4.5" fill="#1abc9c"/>
</svg>"##
);

cached_svg!(
    file_pdf,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <path d="M14 6 L40 6 L52 18 L52 56 C52 57.7 50.7 59 49 59 L14 59 C12.3 59 11 57.7 11 56 L11 9 C11 7.3 12.3 6 14 6 Z" fill="#3b2326" stroke="#da4453" stroke-width="1.8"/>
  <path d="M40 6 L40 18 L52 18 Z" fill="#da4453"/>
  <rect x="16" y="34" width="31" height="14" rx="3" fill="#da4453"/>
  <path d="M21 44 V38 H24.5 C26 38 26.8 38.7 26.8 39.8 C26.8 40.9 26 41.6 24.5 41.6 H21 M30 44 V38 H33 C35 38 36 39 36 41 C36 43 35 44 33 44 Z M39 44 V38 H44 M39 41 H43" fill="none" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##
);

cached_svg!(
    file_archive,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect x="10" y="10" width="44" height="44" rx="6" fill="#3a2f20" stroke="#f39c12" stroke-width="1.8"/>
  <rect x="28" y="10" width="8" height="44" fill="#f39c12" opacity="0.25"/>
  <rect x="29" y="15" width="6" height="4" rx="1" fill="#f39c12"/>
  <rect x="29" y="23" width="6" height="4" rx="1" fill="#f39c12"/>
  <rect x="29" y="31" width="6" height="4" rx="1" fill="#f39c12"/>
  <rect x="27" y="39" width="10" height="8" rx="2" fill="#f39c12"/>
</svg>"##
);

/// Render a monochrome UI icon tinted with `color`.
pub fn ui_icon<'a>(handle: svg::Handle, size: f32, color: Color) -> svg::Svg<'a> {
    svg(handle)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_, _| svg::Style { color: Some(color) })
}

/// Pick the best Breeze-style vector icon for a filesystem entry.
pub fn entry_icon<'a>(entry: &FileEntry, size: f32) -> svg::Svg<'a> {
    let handle = if entry.kind == FileKind::Directory {
        folder_breeze()
    } else if entry.symlink_target_is_dir {
        folder_symlink()
    } else if entry.is_archive() {
        file_archive()
    } else if entry.is_pdf() {
        file_pdf()
    } else if entry.is_image() {
        file_image()
    } else if entry.is_video() {
        file_video()
    } else if entry.mime_type.starts_with("audio/") {
        file_audio()
    } else if is_code_file(entry) {
        file_code()
    } else if entry.mime_type.starts_with("text/") {
        file_text()
    } else {
        file_generic()
    };

    svg(handle)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
}

fn is_code_file(entry: &FileEntry) -> bool {
    matches!(
        entry.extension.as_deref(),
        Some(
            "rs" | "py"
                | "js"
                | "ts"
                | "tsx"
                | "jsx"
                | "c"
                | "h"
                | "cpp"
                | "hpp"
                | "java"
                | "go"
                | "sh"
                | "fish"
                | "toml"
                | "json"
                | "yaml"
                | "yml"
                | "html"
                | "css"
                | "sql"
                | "xml"
                | "nix"
                | "lua"
        )
    )
}
