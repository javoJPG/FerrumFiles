use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyChord {
    pub modifiers: Modifiers,
    pub key: String,
}

impl KeyChord {
    pub fn parse(spec: &str) -> Option<Self> {
        let mut modifiers = Modifiers::default();
        let mut key = None;
        for raw_part in spec.split('+') {
            let part = raw_part.trim().to_ascii_lowercase();
            match part.as_str() {
                "ctrl" | "control" => modifiers.ctrl = true,
                "shift" => modifiers.shift = true,
                "alt" => modifiers.alt = true,
                "" => {}
                other => key = Some(other.to_string()),
            }
        }
        Some(Self {
            modifiers,
            key: key?,
        })
    }

    pub fn matches(&self, key_lower: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        self.key == key_lower
            && self.modifiers.ctrl == ctrl
            && self.modifiers.shift == shift
            && self.modifiers.alt == alt
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KeybindingsConfig {
    pub command_palette: String,
    pub split_pane: String,
    pub quick_preview: String,
    pub toggle_terminal: String,
    pub focus_path_bar: String,
    pub filter_current: String,
    pub global_search: String,
    pub new_tab: String,
    pub close_tab: String,
    pub toggle_hidden: String,
    pub undo: String,
    pub redo: String,
    pub copy: String,
    pub cut: String,
    pub paste: String,
    pub rename: String,
    pub trash: String,
    pub new_folder: String,
}

impl Default for KeybindingsConfig {
    fn default() -> Self {
        Self {
            command_palette: "ctrl+k".to_string(),
            split_pane: "ctrl+shift+e".to_string(),
            quick_preview: "space".to_string(),
            toggle_terminal: "f4".to_string(),
            focus_path_bar: "ctrl+l".to_string(),
            filter_current: "/".to_string(),
            global_search: "ctrl+f".to_string(),
            new_tab: "ctrl+t".to_string(),
            close_tab: "ctrl+w".to_string(),
            toggle_hidden: "ctrl+h".to_string(),
            undo: "ctrl+z".to_string(),
            redo: "ctrl+shift+z".to_string(),
            copy: "ctrl+c".to_string(),
            cut: "ctrl+x".to_string(),
            paste: "ctrl+v".to_string(),
            rename: "f2".to_string(),
            trash: "delete".to_string(),
            new_folder: "ctrl+shift+n".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_match_keychord() {
        let chord = KeyChord::parse("ctrl+shift+e").unwrap();
        assert!(chord.matches("e", true, true, false));
        assert!(!chord.matches("e", true, false, false));
    }
}
