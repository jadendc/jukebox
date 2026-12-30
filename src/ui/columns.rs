//! The columns of a row.

use crate::api::Found;

/// The text of a row, to be cut to the pane's width.
pub(super) fn row(found: &Found) -> String {
    let Found { kind, name, by, .. } = found;
    if kind.is_empty() {
        format!("▸ {name}")
    } else if by.is_empty() {
        format!("{kind:<9}{name}")
    } else {
        format!("{kind:<9}{name} · {by}")
    }
}
