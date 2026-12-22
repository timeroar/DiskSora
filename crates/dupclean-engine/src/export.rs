use crate::model::ToolResult;
use anyhow::Result;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

pub fn export_json(result: &ToolResult, path: &Path, pretty: bool) -> Result<()> {
    let mut file = BufWriter::new(File::create(path)?);
    if pretty {
        serde_json::to_writer_pretty(&mut file, result)?;
    } else {
        serde_json::to_writer(&mut file, result)?;
    }
    file.flush()?;
    Ok(())
}

pub fn export_txt(result: &ToolResult, path: &Path) -> Result<()> {
    let mut f = BufWriter::new(File::create(path)?);
    match result {
        ToolResult::Duplicates { groups, incomplete } => {
            if *incomplete {
                writeln!(f, "# 结果不完整（扫描被停止）")?;
            }
            for (gi, g) in groups.iter().enumerate() {
                writeln!(
                    f,
                    "\n=== 组 {}  单份 {}  可释放 {} ===",
                    gi + 1,
                    crate::util::format_bytes(g.size_each),
                    crate::util::format_bytes(g.reclaimable)
                )?;
                for file in &g.files {
                    let tag = if file.suggested_keep { " [建议保留]" } else { "" };
                    let refer = if file.is_reference { " [参考]" } else { "" };
                    writeln!(f, "{}{}{}", file.path.display(), tag, refer)?;
                }
            }
        }
        ToolResult::Flat { items, incomplete, tool } => {
            writeln!(f, "# 工具: {tool}")?;
            if *incomplete {
                writeln!(f, "# 结果不完整")?;
            }
            for it in items {
                writeln!(f, "{}\t{}\t{}", it.path.display(), it.size, it.extra)?;
            }
        }
        ToolResult::DiskUsage { root, incomplete } => {
            if *incomplete {
                writeln!(f, "# 结果不完整")?;
            }
            fn walk(f: &mut BufWriter<File>, node: &crate::model::DiskNode, depth: usize) -> Result<()> {
                let indent = "  ".repeat(depth);
                writeln!(
                    f,
                    "{}{}\t逻辑 {}\t分配 {}",
                    indent,
                    node.name,
                    crate::util::format_bytes(node.logical_size),
                    crate::util::format_bytes(node.allocated_size)
                )?;
                for c in &node.children {
                    walk(f, c, depth + 1)?;
                }
                Ok(())
            }
            walk(&mut f, root, 0)?;
        }
        ToolResult::Empty => {
            writeln!(f, "# 无结果")?;
        }
    }
    f.flush()?;
    Ok(())
}

pub fn export_csv(result: &ToolResult, path: &Path) -> Result<()> {
    let mut wtr = csv::Writer::from_path(path)?;
    match result {
        ToolResult::Duplicates { groups, .. } => {
            wtr.write_record([
                "group",
                "path",
                "size",
                "modified",
                "suggested_keep",
                "reclaimable_group",
            ])?;
            for (gi, g) in groups.iter().enumerate() {
                for file in &g.files {
                    wtr.write_record(&[
                        (gi + 1).to_string(),
                        file.path.display().to_string(),
                        file.size.to_string(),
                        file.modified.to_string(),
                        file.suggested_keep.to_string(),
                        g.reclaimable.to_string(),
                    ])?;
                }
            }
        }
        ToolResult::Flat { items, .. } => {
            wtr.write_record(["path", "size", "modified", "extra", "suggested_name"])?;
            for it in items {
                wtr.write_record(&[
                    it.path.display().to_string(),
                    it.size.to_string(),
                    it.modified.to_string(),
                    it.extra.clone(),
                    it.suggested_name.clone().unwrap_or_default(),
                ])?;
            }
        }
        ToolResult::DiskUsage { root, .. } => {
            wtr.write_record(["path", "name", "logical", "allocated", "is_dir"])?;
            fn walk(wtr: &mut csv::Writer<File>, node: &crate::model::DiskNode) -> Result<()> {
                wtr.write_record(&[
                    node.path.display().to_string(),
                    node.name.clone(),
                    node.logical_size.to_string(),
                    node.allocated_size.to_string(),
                    node.is_dir.to_string(),
                ])?;
                for c in &node.children {
                    walk(wtr, c)?;
                }
                Ok(())
            }
            walk(&mut wtr, root)?;
        }
        ToolResult::Empty => {
            wtr.write_record(["message"])?;
            wtr.write_record(["empty"])?;
        }
    }
    wtr.flush()?;
    Ok(())
}
