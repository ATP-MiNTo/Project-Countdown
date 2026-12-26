//! The list of apps being asked to quit, and the processes that must be left alone.

use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// One top-level window that was asked to close.
#[derive(Clone, Debug)]
pub struct WindowState {
    pub pid: u32,
    pub title: String,
    pub open: bool,
    /// False when the close request was refused, for example by an admin app.
    pub asked: bool,
    /// Set for windows of a host program that runs several unrelated apps.
    pub own_row: bool,
}

/// One app as listed on screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AppRow {
    pub name: String,
    pub open: bool,
    /// Still open and able to close by itself, so worth waiting for.
    #[serde(skip)]
    pub waiting: bool,
}

/// Groups windows by process, keeping the order of first appearance.
///
/// An app with one window is named after its title, one with several after the
/// description of its program.
pub fn group(windows: &[WindowState], descriptions: &HashMap<u32, String>) -> Vec<AppRow> {
    let mut groups: Vec<Vec<&WindowState>> = Vec::new();
    let mut by_pid: HashMap<u32, usize> = HashMap::new();
    for window in windows {
        let index = match by_pid.get(&window.pid) {
            Some(&index) if !window.own_row => index,
            _ => {
                by_pid.insert(window.pid, groups.len());
                groups.push(Vec::new());
                groups.len() - 1
            }
        };
        groups[index].push(window);
    }
    groups
        .iter()
        .filter_map(|list| {
            let first = list.first()?;
            let name = match descriptions.get(&first.pid) {
                Some(description) if list.len() > 1 && !description.is_empty() => description,
                _ => &first.title,
            };
            Some(AppRow {
                name: name.clone(),
                open: list.iter().any(|w| w.open),
                waiting: list.iter().any(|w| w.open && w.asked),
            })
        })
        .collect()
}

/// The given process and all of its ancestors.
///
/// Windows reuses process ids, so a parent only counts when it was created
/// no later than its child.
pub fn ancestor_chain(
    start: u32,
    parent_of: impl Fn(u32) -> Option<u32>,
    created: impl Fn(u32) -> Option<u64>,
) -> HashSet<u32> {
    let mut chain = HashSet::from([start]);
    let mut child = start;
    while let Some(parent) = parent_of(child) {
        let older = matches!(
            (created(parent), created(child)),
            (Some(p), Some(c)) if p <= c
        );
        if parent == 0 || !older || !chain.insert(parent) {
            break;
        }
        child = parent;
    }
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(pid: u32, title: &str, open: bool, asked: bool) -> WindowState {
        WindowState {
            pid,
            title: title.into(),
            open,
            asked,
            own_row: false,
        }
    }

    #[test]
    fn groups_by_process() {
        let descriptions = HashMap::from([(1, "Editor".to_string()), (2, "Sheets".to_string())]);
        let rows = group(
            &[
                window(1, "a.txt - Editor", false, true),
                window(2, "Budget.xlsx - Sheets", true, true),
                window(1, "b.txt - Editor", true, true),
                window(3, "Admin tool", true, false),
            ],
            &descriptions,
        );
        let summary: Vec<_> = rows
            .iter()
            .map(|r| (r.name.as_str(), r.open, r.waiting))
            .collect();
        assert_eq!(
            summary,
            [
                ("Editor", true, true),
                ("Budget.xlsx - Sheets", true, true),
                ("Admin tool", true, false),
            ]
        );
    }

    #[test]
    fn hosted_apps_keep_their_own_rows() {
        let hosted = |title| WindowState {
            own_row: true,
            ..window(4, title, true, true)
        };
        let rows = group(&[hosted("Calculator"), hosted("Photos")], &HashMap::new());
        let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Calculator", "Photos"]);
    }

    #[test]
    fn chain_stops_at_recycled_ids() {
        // 10 -> 20 -> 30, where 30 is a newer process that reused the parent's id.
        let parent = |pid| match pid {
            10 => Some(20),
            20 => Some(30),
            30 => Some(40),
            _ => None,
        };
        let created = |pid| match pid {
            10 => Some(300),
            20 => Some(200),
            30 => Some(900),
            _ => Some(100),
        };
        assert_eq!(ancestor_chain(10, parent, created), HashSet::from([10, 20]));
    }

    #[test]
    fn chain_ignores_unknown_parents_and_loops() {
        assert_eq!(
            ancestor_chain(1, |_| Some(2), |pid| (pid == 1).then_some(5)),
            HashSet::from([1])
        );
        assert_eq!(
            ancestor_chain(1, |pid| Some(3 - pid), |_| Some(5)),
            HashSet::from([1, 2])
        );
    }
}
