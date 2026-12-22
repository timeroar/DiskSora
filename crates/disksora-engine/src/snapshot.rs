//! 磁盘占用快照对比
use crate::model::DiskNode;
use crate::tools::space_tree::SpaceTree;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskSnapshot {
    pub name: String,
    pub created_unix: u64,
    pub root_path: PathBuf,
    /// path -> logical size
    pub sizes: HashMap<String, u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotDiff {
    pub added: Vec<(String, u64)>,
    pub removed: Vec<(String, u64)>,
    pub grew: Vec<(String, u64, u64)>,   // path, old, new
    pub shrank: Vec<(String, u64, u64)>,
}

impl DiskSnapshot {
    /// Use the same paths and logical totals as from_tree, without building
    /// another hierarchy of owned paths. Filters only affect the visible view.
    pub fn from_space(name: &str, tree: &SpaceTree, id: usize) -> Self {
        fn visit(tree: &SpaceTree, id: usize, path: &mut PathBuf, sizes: &mut HashMap<String, u64>) {
            let node = &tree.nodes[id];
            sizes.insert(path.display().to_string(), node.size);
            if let Some(folder) = &node.folder {
                for &child in &folder.children {
                    path.push(tree.nodes[child].name.as_ref());
                    visit(tree, child, path, sizes);
                    path.pop();
                }
            }
        }
        let source = tree.unfiltered();
        let mut snap = Self::from_tree(name, &source.disk_node(id, false));
        visit(&source, id, &mut snap.root_path.clone(), &mut snap.sizes);
        snap
    }

    pub fn from_tree(name: &str, root: &DiskNode) -> Self {
        let mut sizes = HashMap::new();
        fn walk(n: &DiskNode, out: &mut HashMap<String, u64>) {
            out.insert(n.path.display().to_string(), n.logical_size);
            for c in &n.children {
                walk(c, out);
            }
        }
        walk(root, &mut sizes);
        Self {
            name: name.into(),
            created_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            root_path: root.path.clone(),
            sizes,
        }
    }

    pub fn save(&self, dir: &Path) -> Result<PathBuf> {
        fs::create_dir_all(dir)?;
        let safe: String = self
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let path = dir.join(format!("snap-{safe}-{}.json", self.created_unix));
        use std::io::Write;
        let mut writer = std::io::BufWriter::new(fs::File::create(&path)?);
        serde_json::to_writer_pretty(&mut writer, self)?;
        writer.flush()?;
        Ok(path)
    }

    pub fn load(path: &Path) -> Result<Self> {
        crate::cloud_file::require_local(path)?;
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }

    pub fn diff(&self, newer: &DiskSnapshot) -> SnapshotDiff {
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let mut grew = Vec::new();
        let mut shrank = Vec::new();
        for (k, new_sz) in &newer.sizes {
            match self.sizes.get(k) {
                None => added.push((k.clone(), *new_sz)),
                Some(old) if new_sz > old => grew.push((k.clone(), *old, *new_sz)),
                Some(old) if new_sz < old => shrank.push((k.clone(), *old, *new_sz)),
                _ => {}
            }
        }
        for (k, old_sz) in &self.sizes {
            if !newer.sizes.contains_key(k) {
                removed.push((k.clone(), *old_sz));
            }
        }
        SnapshotDiff {
            added,
            removed,
            grew,
            shrank,
        }
    }

    /// 配置目录下的 snapshots 子目录。
    pub fn snapshots_dir(config: &crate::config::AppConfig) -> PathBuf {
        config.config_dir().join("snapshots")
    }

    /// 列出目录中可读的快照（按 created_unix 降序）。
    pub fn list_in_dir(dir: &Path) -> Result<Vec<(PathBuf, Self)>> {
        let mut out = Vec::new();
        if !dir.is_dir() {
            return Ok(out);
        }
        for ent in fs::read_dir(dir)? {
            let ent = ent?;
            let path = ent.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(snap) = Self::load(&path) {
                out.push((path, snap));
            }
        }
        out.sort_by(|a, b| b.1.created_unix.cmp(&a.1.created_unix));
        Ok(out)
    }

    /// 载入指定扫描根路径最近一次快照。
    pub fn load_latest_for_root(dir: &Path, root: &Path) -> Result<Option<(PathBuf, Self)>> {
        // Avoid retaining every previous scan in memory at the same time.
        if !dir.is_dir() {
            return Ok(None);
        }
        let root_s = root.display().to_string();
        let mut newest: Option<(PathBuf, Self)> = None;
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("json")
                && let Ok(snap) = Self::load(&path)
                && (snap.root_path == root || snap.root_path.display().to_string() == root_s)
                && newest.as_ref().is_none_or(|(_, old)| snap.created_unix > old.created_unix)
            {
                newest = Some((path, snap));
            }
        }
        Ok(newest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DiskNode;

    #[test]
    fn snapshot_diff_detects_growth() {
        let root = DiskNode {
            path: PathBuf::from("/t"),
            name: "t".into(),
            logical_size: 10,
            allocated_size: 10,
            is_dir: true,
            children: vec![DiskNode {
                path: PathBuf::from("/t/a"),
                name: "a".into(),
                logical_size: 10,
                allocated_size: 10,
                is_dir: false,
                children: vec![],
            }],
        };
        let old = DiskSnapshot::from_tree("old", &root);
        let mut newer_root = root.clone();
        newer_root.children[0].logical_size = 20;
        newer_root.logical_size = 20;
        let newer = DiskSnapshot::from_tree("new", &newer_root);
        let d = old.diff(&newer);
        assert_eq!(d.grew.len(), 2); // /t and /t/a
    }

    #[test]
    fn load_latest_for_root_picks_newest() {
        let dir = tempfile::tempdir().unwrap();
        let root = DiskNode {
            path: PathBuf::from("/t"),
            name: "t".into(),
            logical_size: 10,
            allocated_size: 10,
            is_dir: true,
            children: vec![],
        };
        let mut old = DiskSnapshot::from_tree("old", &root);
        old.created_unix = 100;
        let mut new = DiskSnapshot::from_tree("new", &root);
        new.created_unix = 200;
        old.save(dir.path()).unwrap();
        new.save(dir.path()).unwrap();
        let loaded = DiskSnapshot::load_latest_for_root(dir.path(), Path::new("/t"))
            .unwrap()
            .unwrap()
            .1;
        assert_eq!(loaded.name, "new");
        assert_eq!(loaded.created_unix, 200);
    }
}
