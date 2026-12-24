//! The current view before stacks hide members. Album membership, filtering and
//! held results are taken from the same query as the grid.
use crate::{LibrarySource, Session};
use lightcraft_catalog::{PhotoId, StackId};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct StackReview {
    pub stack: StackId,
    pub members: Vec<PhotoId>,
    pub previous: bool,
    pub next: bool,
}

impl Session {
    /// Current grid order including just the collapsed members in this view.
    pub fn including_collapsed(&mut self) -> Vec<PhotoId> {
        let visible = self.visible_cloned();
        if self.source == LibrarySource::RecentlyDeleted || self.catalog.stacks().all(|s| !s.collapsed) {
            return visible;
        }
        let mut pool: HashSet<_> = match &self.base {
            Some((_, _, ids)) => ids.iter().copied().collect(),
            None => {
                let filter = self.view_filter(self.source, &self.filter);
                self.catalog.query(&filter, &self.sort).into_iter().collect()
            }
        };
        if self.source == LibrarySource::Missing {
            pool.retain(|&id| crate::cmd::missing::is_missing(&self.catalog, &self.media.availability, id));
        }
        let mut all = Vec::with_capacity(pool.len());
        for id in visible {
            if let Some(stack) = self.catalog.stack_of(id).filter(|s| s.collapsed) {
                all.extend(stack.photos.iter().copied().filter(|p| pool.contains(p)));
            } else {
                all.push(id);
            }
        }
        all
    }

    /// In grid order, with each stack occurring once even if it is expanded.
    pub fn stack_review(&mut self, from: PhotoId, direction: i8) -> Result<StackReview, String> {
        if self.source == LibrarySource::RecentlyDeleted {
            return Err("Leave Recently Deleted to compare stacks".into());
        }
        let current = self.catalog.stack_of(from).ok_or("Choose a stacked photo")?.id;
        let mut groups = Vec::<(StackId, Vec<PhotoId>)>::new();
        let mut positions = HashMap::new();
        for id in self.including_collapsed() {
            if let Some(st) = self.catalog.stack_of(id) {
                let index = *positions.entry(st.id).or_insert_with(|| {
                    groups.push((st.id, Vec::new()));
                    groups.len() - 1
                });
                groups[index].1.push(id);
            }
        }
        let &here = positions.get(&current).ok_or("This stack is outside the view")?;
        let eligible = |i: &usize| groups[*i].1.len() >= 2;
        let i = match direction {
            -1 => (0..here).rev().find(eligible).ok_or("No previous stack")?,
            0 if eligible(&here) => here,
            0 => return Err("At least two members of the stack must match the current view".into()),
            1 => (here + 1..groups.len()).find(eligible).ok_or("No next stack")?,
            _ => return Err("Expected previous, current or next".into()),
        };
        Ok(StackReview {
            stack: groups[i].0,
            members: groups[i].1.clone(),
            previous: (0..i).any(|n| eligible(&n)),
            next: (i + 1..groups.len()).any(|n| eligible(&n)),
        })
    }
}
