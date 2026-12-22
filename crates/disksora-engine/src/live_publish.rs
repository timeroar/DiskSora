//! 扫描中节流发布中间结果，避免每个命中都锁界面。

use crate::model::{DuplicateGroup, FlatItem, ToolResult};
use crate::progress::ScanControl;
use std::time::{Duration, Instant};

pub struct LiveFlatPublisher {
    last_at: Instant,
    last_len: usize,
    tool: String,
    min_items: usize,
    min_interval: Duration,
}

impl LiveFlatPublisher {
    pub fn new(tool: impl Into<String>) -> Self {
        Self {
            last_at: Instant::now() - Duration::from_secs(1),
            last_len: 0,
            tool: tool.into(),
            min_items: 4,
            min_interval: Duration::from_millis(200),
        }
    }

    pub fn note(&mut self, control: &ScanControl, items: &[FlatItem]) {
        let grew = items.len().saturating_sub(self.last_len) >= self.min_items;
        let due = self.last_at.elapsed() >= self.min_interval;
        if items.is_empty() || (!grew && !due) {
            return;
        }
        if items.len() == self.last_len && !due {
            return;
        }
        control.publish_live(ToolResult::Flat {
            items: items.to_vec(),
            incomplete: true,
            tool: self.tool.clone(),
        });
        self.last_at = Instant::now();
        self.last_len = items.len();
    }

    pub fn flush(&mut self, control: &ScanControl, items: &[FlatItem]) {
        if items.len() == self.last_len {
            return;
        }
        control.publish_live(ToolResult::Flat {
            items: items.to_vec(),
            incomplete: true,
            tool: self.tool.clone(),
        });
        self.last_at = Instant::now();
        self.last_len = items.len();
    }
}

pub struct LiveDupPublisher {
    last_at: Instant,
    last_groups: usize,
    min_groups: usize,
    min_interval: Duration,
}

impl LiveDupPublisher {
    pub fn new() -> Self {
        Self {
            last_at: Instant::now() - Duration::from_secs(1),
            last_groups: 0,
            min_groups: 1,
            min_interval: Duration::from_millis(250),
        }
    }

    pub fn note(&mut self, control: &ScanControl, groups: &[DuplicateGroup]) {
        if groups.is_empty() {
            return;
        }
        let grew = groups.len().saturating_sub(self.last_groups) >= self.min_groups;
        let due = self.last_at.elapsed() >= self.min_interval;
        if !grew && !due {
            return;
        }
        if groups.len() == self.last_groups && !due {
            return;
        }
        control.publish_live(ToolResult::Duplicates {
            groups: groups.to_vec(),
            incomplete: true,
        });
        self.last_at = Instant::now();
        self.last_groups = groups.len();
    }
}

impl Default for LiveDupPublisher {
    fn default() -> Self {
        Self::new()
    }
}
