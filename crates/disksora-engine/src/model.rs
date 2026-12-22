use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HashAlgorithm {
    Blake3,
    Xxh3,
    Crc32,
}

impl Default for HashAlgorithm {
    fn default() -> Self {
        Self::Blake3
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DuplicateMethod {
    Hash,
    Size,
    Name,
    SizeAndName,
}

impl Default for DuplicateMethod {
    fn default() -> Self {
        Self::Hash
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileItem {
    pub path: PathBuf,
    pub size: u64,
    pub modified: u64,
    pub hash: Option<String>,
    /// 硬链接组标识（同卷+文件索引）；同 id 只计一份可释放空间
    pub hardlink_id: Option<u128>,
    pub is_reference: bool,
    pub suggested_keep: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub key: String,
    pub size_each: u64,
    pub files: Vec<FileItem>,
    /// 可释放空间（同硬链接只算一份）
    pub reclaimable: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlatItem {
    pub path: PathBuf,
    pub size: u64,
    pub modified: u64,
    pub extra: String,
    pub suggested_name: Option<String>,
    pub is_reference: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskNode {
    pub path: PathBuf,
    pub name: String,
    pub logical_size: u64,
    pub allocated_size: u64,
    pub is_dir: bool,
    pub children: Vec<DiskNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ToolResult {
    Duplicates {
        groups: Vec<DuplicateGroup>,
        incomplete: bool,
    },
    Flat {
        items: Vec<FlatItem>,
        incomplete: bool,
        tool: String,
    },
    DiskUsage {
        root: DiskNode,
        incomplete: bool,
    },
    Empty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CleanDestination {
    RecycleBin,
    /// 移动到目标目录（源删除）。
    Move(PathBuf),
    /// 复制到目标目录（源保留）。
    Copy(PathBuf),
    PermanentDelete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanPlan {
    pub paths: Vec<PathBuf>,
    pub destination: CleanDestination,
    pub estimated_reclaimable: u64,
    pub will_empty_groups: Vec<String>,
    /// 移动/复制时保留相对目录结构（相对 structure_base；未设则仅文件名）。
    #[serde(default)]
    pub preserve_structure: bool,
    /// 保留结构时的相对根；通常为扫描包含路径。
    #[serde(default)]
    pub structure_base: Option<PathBuf>,
}
