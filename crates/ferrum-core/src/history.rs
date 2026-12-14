use crate::uri::VfsUri;

const MAX_HISTORY: usize = 256;

/// Browser-like back/forward navigation stack for a tab.
#[derive(Debug, Clone)]
pub struct NavHistory {
    entries: Vec<VfsUri>,
    index: usize,
}

impl NavHistory {
    pub fn new(initial: VfsUri) -> Self {
        Self {
            entries: vec![initial],
            index: 0,
        }
    }

    pub fn current(&self) -> &VfsUri {
        &self.entries[self.index]
    }

    pub fn can_go_back(&self) -> bool {
        self.index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }

    pub fn push(&mut self, uri: VfsUri) {
        if self.current() == &uri {
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(uri);
        if self.entries.len() > MAX_HISTORY {
            self.entries.remove(0);
        }
        self.index = self.entries.len() - 1;
    }

    pub fn go_back(&mut self) -> Option<&VfsUri> {
        if self.can_go_back() {
            self.index -= 1;
            Some(self.current())
        } else {
            None
        }
    }

    pub fn go_forward(&mut self) -> Option<&VfsUri> {
        if self.can_go_forward() {
            self.index += 1;
            Some(self.current())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_back_forward_push() {
        let a = VfsUri::from_local_path("/a");
        let b = VfsUri::from_local_path("/b");
        let c = VfsUri::from_local_path("/c");
        let mut h = NavHistory::new(a.clone());
        h.push(b.clone());
        assert!(h.can_go_back());
        assert_eq!(h.go_back(), Some(&a));
        assert!(h.can_go_forward());
        h.push(c.clone());
        assert!(!h.can_go_forward());
        assert_eq!(h.current(), &c);
    }
}
