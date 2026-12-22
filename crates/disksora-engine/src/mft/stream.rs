//! Link records straight into the shared index as chunks arrive. Only record
//! numbers wait for a missing parent. Names and data stay in the parser's map.
use super::build::{ROOT_RECORD, file_sizes, visible_names};
use super::parse::{ParsedRecord, filetime_to_unix, record_number_of, reparse_is_name_surrogate};
use crate::progress::ScanControl;
use crate::tools::space_tree::LiveSpace;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::ops::Range;
use std::path::Path;

#[derive(Clone, Copy)]
enum Parent {
    // For a subfolder scan, follow only the components leading to that root.
    Prefix(usize),
    Inside { id: usize, depth: usize },
    Outside,
}

pub(super) struct LiveRead<'a> {
    space: &'a LiveSpace,
    root: usize,
    components: Vec<String>,
    recursive: bool,
    excluded: Option<&'a dyn Fn(&Path) -> bool>,
    parents: HashMap<u64, Parent>,
    waiting: HashMap<u64, Vec<u64>>,
    // Dense slot numbers, one primary link per record. The final pass handles
    // additional hard links and names from merged extension records.
    pub(super) ids: Vec<usize>,
}

impl<'a> LiveRead<'a> {
    pub(super) fn new(
        space: &'a LiveSpace,
        root: usize,
        relative: &Path,
        recursive: bool,
        excluded: Option<&'a dyn Fn(&Path) -> bool>,
    ) -> Self {
        Self {
            space,
            root,
            components: relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect(),
            recursive,
            excluded,
            parents: HashMap::new(),
            waiting: HashMap::new(),
            ids: Vec::new(),
        }
    }

    pub(super) fn chunk(
        &mut self,
        records: &HashMap<u64, ParsedRecord>,
        slots: Range<u64>,
        control: &ScanControl,
    ) -> io::Result<()> {
        let mut ready = Vec::new();
        for slot in slots {
            ready.push(slot);
            // Iterative even for a deep, reverse-ordered chain. Never pause
            // while holding the live mutex, including a large delayed subtree.
            while let Some(number) = ready.pop() {
                control.wait_if_paused();
                if control.is_stop_requested() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let Some(rec) = records.get(&number) else {
                    continue;
                };
                if !rec.in_use || record_number_of(rec.base_ref) != 0 {
                    continue;
                }
                let location = if number == ROOT_RECORD {
                    self.prefix(0)
                } else {
                    let Some(name) = visible_names(rec).next() else {
                        continue;
                    };
                    let parent = record_number_of(name.parent_ref);
                    let Some(&location) = self.parents.get(&parent) else {
                        self.waiting.entry(parent).or_default().push(number);
                        continue;
                    };
                    self.link(location, rec, &name.name)
                };
                if rec.is_directory() {
                    let location = if rec.reparse_tag.is_some_and(reparse_is_name_surrogate) {
                        Parent::Outside
                    } else {
                        location
                    };
                    self.parents.insert(number, location);
                    if let Some(mut pending) = self.waiting.remove(&number) {
                        ready.append(&mut pending);
                    }
                }
            }
        }
        Ok(())
    }

    fn prefix(&self, next: usize) -> Parent {
        if next == self.components.len() {
            Parent::Inside {
                id: self.root,
                depth: 0,
            }
        } else {
            Parent::Prefix(next)
        }
    }

    fn link(&mut self, parent: Parent, rec: &ParsedRecord, name: &str) -> Parent {
        match parent {
            Parent::Outside => Parent::Outside,
            Parent::Prefix(i) => {
                if rec.is_directory() && name.eq_ignore_ascii_case(&self.components[i]) {
                    self.prefix(i + 1)
                } else {
                    Parent::Outside
                }
            }
            Parent::Inside { id, depth } => {
                if (!self.recursive && depth > 0)
                    || self.excluded.is_some_and(|skip| {
                        let path = self.space.lock().path(id);
                        skip(&path.join(name))
                    })
                {
                    return Parent::Outside;
                }
                let child = {
                    let mut tree = self.space.lock();
                    let child = tree.push(
                        id,
                        OsStr::new(name),
                        file_sizes(rec),
                        filetime_to_unix(rec.modified_filetime),
                    );
                    tree.active_folder = Some(if rec.is_directory() { child } else { id });
                    child
                };
                let slot = rec.record_number as usize;
                if self.ids.len() <= slot {
                    self.ids.resize(slot + 1, 0);
                }
                self.ids[slot] = child;
                Parent::Inside {
                    id: child,
                    depth: depth + 1,
                }
            }
        }
    }

    pub(super) fn current_path(&self) -> std::path::PathBuf {
        let tree = self.space.lock();
        tree.path(tree.active_folder.unwrap_or(self.root))
    }
}
