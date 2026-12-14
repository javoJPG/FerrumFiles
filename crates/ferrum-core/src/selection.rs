use crate::uri::VfsUri;
use std::collections::HashSet;

/// Multi-selection state with anchor support for Shift+Click range selection.
#[derive(Debug, Clone, Default)]
pub struct Selection {
    selected: HashSet<VfsUri>,
    anchor: Option<usize>,
    cursor: Option<usize>,
}

impl Selection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn len(&self) -> usize {
        self.selected.len()
    }

    pub fn contains(&self, uri: &VfsUri) -> bool {
        self.selected.contains(uri)
    }

    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    pub fn iter(&self) -> impl Iterator<Item = &VfsUri> {
        self.selected.iter()
    }

    pub fn select_single(&mut self, idx: usize, uri: VfsUri) {
        self.selected.clear();
        self.selected.insert(uri);
        self.anchor = Some(idx);
        self.cursor = Some(idx);
    }

    pub fn toggle(&mut self, idx: usize, uri: VfsUri) {
        if !self.selected.remove(&uri) {
            self.selected.insert(uri);
        }
        self.anchor = Some(idx);
        self.cursor = Some(idx);
    }

    pub fn select_range(&mut self, target_idx: usize, ordered_uris: &[VfsUri]) {
        if ordered_uris.is_empty() {
            return;
        }
        let anchor = self.anchor.unwrap_or(0).min(ordered_uris.len() - 1);
        let target = target_idx.min(ordered_uris.len() - 1);
        let (start, end) = if anchor <= target {
            (anchor, target)
        } else {
            (target, anchor)
        };
        self.selected.clear();
        for uri in &ordered_uris[start..=end] {
            self.selected.insert(uri.clone());
        }
        self.cursor = Some(target);
    }

    pub fn select_all(&mut self, ordered_uris: &[VfsUri]) {
        self.selected.clear();
        for uri in ordered_uris {
            self.selected.insert(uri.clone());
        }
    }

    pub fn snapshot(&self) -> HashSet<VfsUri> {
        self.selected.clone()
    }

    pub fn set_from_uris(&mut self, uris: impl IntoIterator<Item = VfsUri>, cursor: Option<usize>) {
        self.selected.clear();
        for uri in uris {
            self.selected.insert(uri);
        }
        if let Some(c) = cursor {
            self.cursor = Some(c);
            if self.anchor.is_none() {
                self.anchor = Some(c);
            }
        }
    }

    pub fn retain_existing(&mut self, existing: &HashSet<VfsUri>) {
        self.selected.retain(|u| existing.contains(u));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_single_toggle_range() {
        let uris: Vec<VfsUri> = (0..5)
            .map(|i| VfsUri::from_local_path(format!("/tmp/f{i}")))
            .collect();
        let mut sel = Selection::new();
        sel.select_single(1, uris[1].clone());
        assert_eq!(sel.len(), 1);
        sel.select_range(3, &uris);
        assert_eq!(sel.len(), 3);
        assert!(sel.contains(&uris[1]));
        assert!(sel.contains(&uris[2]));
        assert!(sel.contains(&uris[3]));
        sel.toggle(2, uris[2].clone());
        assert_eq!(sel.len(), 2);
    }
}
