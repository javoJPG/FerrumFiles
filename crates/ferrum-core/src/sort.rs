use crate::entry::FileEntry;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortField {
    #[default]
    Name,
    Size,
    Modified,
    Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    #[default]
    Ascending,
    Descending,
}

impl SortOrder {
    pub fn toggle(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortSpec {
    pub field: SortField,
    pub order: SortOrder,
    pub folders_first: bool,
    pub natural_sort: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        Self {
            field: SortField::Name,
            order: SortOrder::Ascending,
            folders_first: true,
            natural_sort: true,
        }
    }
}

/// Natural human-friendly comparison (`img2.png` < `img10.png`), case-insensitive with tie-break.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();

    loop {
        match (ai.peek(), bi.peek()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ac), Some(&bc)) => {
                if ac.is_ascii_digit() && bc.is_ascii_digit() {
                    let mut a_num = String::new();
                    while let Some(&c) = ai.peek() {
                        if c.is_ascii_digit() {
                            a_num.push(c);
                            ai.next();
                        } else {
                            break;
                        }
                    }
                    let mut b_num = String::new();
                    while let Some(&c) = bi.peek() {
                        if c.is_ascii_digit() {
                            b_num.push(c);
                            bi.next();
                        } else {
                            break;
                        }
                    }

                    let a_trim = a_num.trim_start_matches('0');
                    let b_trim = b_num.trim_start_matches('0');
                    let num_ord = a_trim
                        .len()
                        .cmp(&b_trim.len())
                        .then_with(|| a_trim.cmp(b_trim));
                    if num_ord != Ordering::Equal {
                        return num_ord;
                    }
                    // Tie-break on leading zeros length so ordering stays total.
                    let len_ord = a_num.len().cmp(&b_num.len());
                    if len_ord != Ordering::Equal {
                        return len_ord;
                    }
                } else {
                    let al = ac.to_lowercase().next().unwrap_or(ac);
                    let bl = bc.to_lowercase().next().unwrap_or(bc);
                    let ch_ord = al.cmp(&bl);
                    if ch_ord != Ordering::Equal {
                        return ch_ord;
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

/// Sort entries in place, automatically using parallel Rayon sort for large directories.
pub fn sort_entries(entries: &mut [FileEntry], spec: SortSpec) {
    let cmp = |a: &FileEntry, b: &FileEntry| -> Ordering {
        if spec.folders_first {
            let ad = a.is_traversable_dir();
            let bd = b.is_traversable_dir();
            if ad != bd {
                return if ad {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
        }

        let name_cmp = || {
            if spec.natural_sort {
                natural_cmp(&a.name, &b.name)
            } else {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            }
        };

        let raw = match spec.field {
            SortField::Name => name_cmp(),
            SortField::Size => a.size.cmp(&b.size).then_with(name_cmp),
            SortField::Modified => a.modified.cmp(&b.modified).then_with(name_cmp),
            SortField::Kind => a.mime_type.cmp(&b.mime_type).then_with(name_cmp),
        };

        match spec.order {
            SortOrder::Ascending => raw,
            SortOrder::Descending => raw.reverse(),
        }
    };

    if entries.len() >= 2048 {
        entries.par_sort_unstable_by(cmp);
    } else {
        entries.sort_unstable_by(cmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_ordering_works() {
        let mut names = vec![
            "img10.png",
            "img2.png",
            "img1.png",
            "IMG20.png",
            "alpha.txt",
        ];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec![
                "alpha.txt",
                "img1.png",
                "img2.png",
                "img10.png",
                "IMG20.png"
            ]
        );
    }
}
