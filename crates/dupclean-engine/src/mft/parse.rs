//! NTFS FILE record parsing from the public on-disk layout.
//! Independent of Arke; no third-party MFT code was copied.

#![allow(dead_code)]

use std::collections::HashMap;

pub const ATTR_STANDARD_INFORMATION: u32 = 0x10;
pub const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
pub const ATTR_FILE_NAME: u32 = 0x30;
pub const ATTR_DATA: u32 = 0x80;
pub const ATTR_REPARSE_POINT: u32 = 0xc0;
pub const ATTR_END: u32 = 0xffff_ffff;

pub const FILE_ATTR_DIRECTORY: u32 = 0x0010;
pub const FILE_ATTR_ARCHIVE: u32 = 0x0020;
pub const FILE_ATTR_REPARSE_POINT: u32 = 0x0400;
pub const FILE_ATTR_OFFLINE: u32 = 0x1000;
pub const FILE_ATTR_RECALL_ON_OPEN: u32 = 0x0004_0000;
pub const FILE_ATTR_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

pub const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xa000_0003;
pub const IO_REPARSE_TAG_SYMLINK: u32 = 0xa000_000c;
pub const IO_REPARSE_TAG_CLOUD: u32 = 0x9000_001a;

/// Name-surrogate bit: junction / volume mount / symlink — do not walk through.
pub fn reparse_is_name_surrogate(tag: u32) -> bool {
    tag & 0x2000_0000 != 0
}

/// OneDrive / cloud placeholder family (IO_REPARSE_TAG_CLOUD … CLOUD_F).
pub fn reparse_is_cloud(tag: u32) -> bool {
    (tag & 0xffff_0fff) == IO_REPARSE_TAG_CLOUD
}

pub fn recall_required_attrs(attributes: u32) -> bool {
    attributes & (FILE_ATTR_OFFLINE | FILE_ATTR_RECALL_ON_OPEN | FILE_ATTR_RECALL_ON_DATA_ACCESS)
        != 0
}

pub fn is_cloud_placeholder(attributes: u32, reparse_tag: Option<u32>) -> bool {
    if recall_required_attrs(attributes) {
        return true;
    }
    reparse_tag.is_some_and(reparse_is_cloud)
}

#[derive(Debug, Clone, Copy)]
pub struct Run {
    pub vcn: u64,
    pub lcn: u64,
    pub clusters: u64,
    pub sparse: bool,
}

#[derive(Debug, Clone)]
pub struct FileNameAttr {
    pub parent_ref: u64,
    pub allocated_size: u64,
    pub real_size: u64,
    pub flags: u32,
    pub namespace: u8,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedRecord {
    pub record_number: u64,
    pub in_use: bool,
    pub is_dir_flag: bool,
    pub sequence: u16,
    pub base_ref: u64,
    pub attributes: u32,
    pub logical_size: u64,
    pub allocated_size: u64,
    pub reparse_tag: Option<u32>,
    pub modified_filetime: u64,
    pub names: Vec<FileNameAttr>,
    pub data_runs: Vec<Run>,
    pub has_unnamed_data: bool,
    pub attr_list_raw: Option<Vec<u8>>,
}

impl ParsedRecord {
    pub fn primary_name(&self) -> Option<&FileNameAttr> {
        self.names
            .iter()
            .find(|n| n.namespace == 1 || n.namespace == 3)
            .or_else(|| self.names.iter().find(|n| n.namespace != 2))
            .or_else(|| self.names.first())
    }

    pub fn is_directory(&self) -> bool {
        self.is_dir_flag || self.attributes & FILE_ATTR_DIRECTORY != 0
    }

    pub fn is_local_content(&self) -> bool {
        !is_cloud_placeholder(self.attributes, self.reparse_tag)
            && !self.reparse_tag.is_some_and(reparse_is_name_surrogate)
    }
}

#[inline]
fn u16_le(buf: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(off..off + 2)?.try_into().ok()?))
}

#[inline]
fn u32_le(buf: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(off..off + 4)?.try_into().ok()?))
}

#[inline]
fn u64_le(buf: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(buf.get(off..off + 8)?.try_into().ok()?))
}

fn read_signed(buf: &[u8]) -> i64 {
    if buf.is_empty() {
        return 0;
    }
    let mut tmp = [0u8; 8];
    tmp[..buf.len()].copy_from_slice(buf);
    if buf[buf.len() - 1] & 0x80 != 0 {
        for b in &mut tmp[buf.len()..] {
            *b = 0xff;
        }
    }
    i64::from_le_bytes(tmp)
}

fn read_unsigned(buf: &[u8]) -> u64 {
    let mut tmp = [0u8; 8];
    if buf.is_empty() {
        return 0;
    }
    tmp[..buf.len()].copy_from_slice(buf);
    u64::from_le_bytes(tmp)
}

/// Restore sector fixups (Update Sequence Array). Returns false if torn/invalid.
pub fn apply_fixups(record: &mut [u8], bytes_per_sector: usize) -> bool {
    if bytes_per_sector == 0 || record.len() < 8 {
        return false;
    }
    let Some(usa_off) = u16_le(record, 4).map(|v| v as usize) else {
        return false;
    };
    let Some(usa_count) = u16_le(record, 6).map(|v| v as usize) else {
        return false;
    };
    if usa_count == 0 {
        return false;
    }
    let sectors = usa_count - 1;
    if sectors == 0 || usa_off + usa_count * 2 > record.len() {
        return false;
    }
    if sectors * bytes_per_sector > record.len() {
        return false;
    }
    let Some(usn) = u16_le(record, usa_off) else {
        return false;
    };
    for i in 0..sectors {
        let sector_end = (i + 1) * bytes_per_sector;
        if sector_end < 2 || sector_end > record.len() {
            return false;
        }
        let pos = sector_end - 2;
        let Some(cur) = u16_le(record, pos) else {
            return false;
        };
        if cur != usn {
            return false;
        }
        let Some(repl) = u16_le(record, usa_off + (i + 1) * 2) else {
            return false;
        };
        record[pos..pos + 2].copy_from_slice(&repl.to_le_bytes());
    }
    true
}

pub fn parse_runlist(data: &[u8], start_vcn: u64) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut off = 0usize;
    let mut vcn = start_vcn;
    let mut prev_lcn: i64 = 0;
    while off < data.len() {
        let header = data[off];
        off += 1;
        if header == 0 {
            break;
        }
        let len_size = (header & 0x0f) as usize;
        let off_size = ((header >> 4) & 0x0f) as usize;
        if len_size == 0 || len_size > 8 || off_size > 8 || off + len_size + off_size > data.len() {
            break;
        }
        let clusters = read_unsigned(&data[off..off + len_size]);
        off += len_size;
        let sparse = off_size == 0;
        let lcn = if sparse {
            0
        } else {
            let lcn_delta = read_signed(&data[off..off + off_size]);
            off += off_size;
            prev_lcn = prev_lcn.wrapping_add(lcn_delta);
            prev_lcn as u64
        };
        if !sparse {
            // off already advanced when not sparse
        } else {
            // off_size == 0: nothing to skip beyond len
        }
        if clusters == 0 {
            break;
        }
        runs.push(Run {
            vcn,
            lcn,
            clusters,
            sparse,
        });
        vcn = vcn.saturating_add(clusters);
    }
    runs
}

fn parse_file_name(value: &[u8]) -> Option<FileNameAttr> {
    if value.len() < 66 {
        return None;
    }
    let parent_ref = u64_le(value, 0)?;
    let allocated_size = u64_le(value, 40)?;
    let real_size = u64_le(value, 48)?;
    let flags = u32_le(value, 56)?;
    let name_len = *value.get(64)? as usize;
    let namespace = *value.get(65)?;
    let name_bytes = value.get(66..66 + name_len * 2)?;
    let mut utf16 = [0u16; u8::MAX as usize];
    for i in 0..name_len {
        let lo = name_bytes[i * 2] as u16;
        let hi = name_bytes[i * 2 + 1] as u16;
        utf16[i] = lo | (hi << 8);
    }
    let name = String::from_utf16_lossy(&utf16[..name_len]);
    Some(FileNameAttr {
        parent_ref,
        allocated_size,
        real_size,
        flags,
        namespace,
        name,
    })
}

/// Stop on malformed headers instead of silently dropping links. An incomplete
/// directory index is insufficient evidence that a folder is empty.
fn walk_attributes(record: &[u8], mut on_attr: impl FnMut(u32, bool, &[u8], &[u8])) -> Option<()> {
    let mut off = u16_le(record, 0x14)? as usize;
    loop {
        let atype = u32_le(record, off)?;
        if atype == ATTR_END {
            return Some(());
        }
        let alen = u32_le(record, off + 4)? as usize;
        let attr = record.get(off..off + alen)?;
        let non_resident = *attr.get(8)? != 0;
        let name_len = *attr.get(9)? as usize;
        let name = if name_len > 0 {
            let name_off = u16_le(attr, 10)? as usize;
            attr.get(name_off..name_off + name_len * 2)?
        } else {
            &[][..]
        };
        if non_resident {
            attr.get(..64)?;
            on_attr(atype, true, name, attr);
        } else {
            attr.get(..24)?;
            let val_len = u32_le(attr, 16)? as usize;
            let val_off = u16_le(attr, 20)? as usize;
            on_attr(atype, false, name, attr.get(val_off..val_off + val_len)?);
        }
        off += alen;
    }
}

/// Parse one FILE record body (after fixups).
pub fn parse_file_record(record: &[u8], record_number: u64) -> Option<ParsedRecord> {
    parse_record(record, record_number, true)
}

/// Directory indexing only needs sizes, names, timestamps and flags. Keep the
/// run list for the separate record-zero bootstrap, never for each user file.
pub(super) fn parse_index_record(record: &[u8], record_number: u64) -> Option<ParsedRecord> {
    parse_record(record, record_number, false)
}

fn parse_record(record: &[u8], record_number: u64, full: bool) -> Option<ParsedRecord> {
    if record.len() < 0x30 || &record[0..4] != b"FILE" {
        return None;
    }
    let flags = u16_le(record, 0x16)?;
    if !full && flags & 1 == 0 {
        return None;
    }
    let sequence = u16_le(record, 0x10)?;
    let base_ref = u64_le(record, 0x20)?;
    let mut out = ParsedRecord {
        record_number,
        in_use: flags & 0x01 != 0,
        is_dir_flag: flags & 0x02 != 0,
        sequence,
        base_ref,
        names: Vec::with_capacity(1),
        ..ParsedRecord::default()
    };

    let mut bad_name = false;
    let complete = walk_attributes(record, |atype, non_res, name, body| match atype {
        ATTR_STANDARD_INFORMATION if !non_res && body.len() >= 36 => {
            if let Some(ft) = u64_le(body, 8) {
                out.modified_filetime = ft;
            }
            if let Some(a) = u32_le(body, 0x20) {
                out.attributes = a;
            }
        }
        ATTR_FILE_NAME if !non_res => {
            if let Some(fnm) = parse_file_name(body) {
                out.names.push(fnm);
            } else {
                bad_name = true;
            }
        }
        ATTR_DATA if name.is_empty() => {
            out.has_unnamed_data = true;
            if non_res {
                if let (Some(alloc), Some(real)) = (u64_le(body, 0x28), u64_le(body, 0x30)) {
                    out.allocated_size = alloc;
                    out.logical_size = real;
                }
                let start_vcn = u64_le(body, 0x10).unwrap_or(0);
                let run_off = u16_le(body, 0x20).unwrap_or(0) as usize;
                if full && run_off < body.len() {
                    out.data_runs = parse_runlist(&body[run_off..], start_vcn);
                }
            } else {
                out.logical_size = body.len() as u64;
                out.allocated_size = body.len() as u64;
            }
        }
        ATTR_REPARSE_POINT => {
            let tag = if non_res { None } else { u32_le(body, 0) };
            out.reparse_tag = tag;
            if tag.is_some() {
                out.attributes |= FILE_ATTR_REPARSE_POINT;
            }
        }
        ATTR_ATTRIBUTE_LIST if full && !non_res => {
            out.attr_list_raw = Some(body.to_vec());
        }
        _ => {}
    });

    if !full && (complete.is_none() || bad_name) {
        return None;
    }

    if !out.has_unnamed_data {
        if let Some(n) = out.primary_name() {
            let real = n.real_size;
            let alloc = n.allocated_size;
            let flags = n.flags;
            out.logical_size = real;
            out.allocated_size = alloc;
            if out.attributes == 0 {
                out.attributes = flags;
            }
        }
    }

    Some(out)
}

pub fn filetime_to_unix(ft: u64) -> u64 {
    const EPOCH_DIFF: u64 = 116_444_736_000_000_000;
    if ft < EPOCH_DIFF {
        return 0;
    }
    (ft - EPOCH_DIFF) / 10_000_000
}

pub fn record_number_of(file_ref: u64) -> u64 {
    file_ref & 0x0000_ffff_ffff_ffff
}

/// Merge extension records (base_ref != 0) into their base.
pub fn merge_base_records(mut bases: HashMap<u64, ParsedRecord>) -> HashMap<u64, ParsedRecord> {
    // Extension records are rare. Move just those out instead of allocating
    // and rehashing a second volume-sized table.
    let mut extensions = Vec::new();
    bases.retain(|_, rec| {
        if !rec.in_use {
            return false;
        }
        if record_number_of(rec.base_ref) == 0 {
            return true;
        }
        extensions.push(std::mem::take(rec));
        false
    });
    for ext in extensions {
        let base_num = record_number_of(ext.base_ref);
        let Some(base) = bases.get_mut(&base_num) else {
            continue;
        };
        if ext.attributes != 0 {
            base.attributes |= ext.attributes;
        }
        if base.modified_filetime == 0 {
            base.modified_filetime = ext.modified_filetime;
        }
        if !ext.names.is_empty() {
            base.names.extend(ext.names);
        }
        if ext.has_unnamed_data && !base.has_unnamed_data {
            base.has_unnamed_data = true;
            base.logical_size = ext.logical_size;
            base.allocated_size = ext.allocated_size;
            base.data_runs = ext.data_runs;
        } else if ext.has_unnamed_data && base.logical_size == 0 {
            base.logical_size = ext.logical_size;
            base.allocated_size = ext.allocated_size;
        }
        if base.reparse_tag.is_none() {
            base.reparse_tag = ext.reparse_tag;
        }
        if let Some(list) = ext.attr_list_raw {
            if base.attr_list_raw.is_none() {
                base.attr_list_raw = Some(list);
            }
        }
    }
    bases
}

pub fn disk_offset_for_vcn(runs: &[Run], vcn: u64, bytes_per_cluster: u64) -> Option<u64> {
    for run in runs {
        if vcn >= run.vcn && vcn < run.vcn + run.clusters {
            if run.sparse {
                return None;
            }
            let delta = vcn - run.vcn;
            return Some(
                run.lcn
                    .saturating_add(delta)
                    .saturating_mul(bytes_per_cluster),
            );
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECTOR: usize = 512;

    fn put_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u64(buf: &mut [u8], off: usize, v: u64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn blank_record() -> Vec<u8> {
        let mut r = vec![0u8; 1024];
        r[0..4].copy_from_slice(b"FILE");
        put_u16(&mut r, 4, 0x30);
        put_u16(&mut r, 6, 3);
        put_u16(&mut r, 0x10, 1);
        put_u16(&mut r, 0x14, 0x38);
        put_u16(&mut r, 0x16, 0x01);
        put_u32(&mut r, 0x18, 1024);
        put_u32(&mut r, 0x1c, 1024);
        put_u16(&mut r, 0x30, 0xDEAD);
        put_u16(&mut r, 0x32, 0x1111);
        put_u16(&mut r, 0x34, 0x2222);
        put_u16(&mut r, 510, 0xDEAD);
        put_u16(&mut r, 1022, 0xDEAD);
        r
    }

    fn write_resident(buf: &mut [u8], off: usize, atype: u32, value: &[u8]) -> usize {
        let header = 24usize;
        let total = (header + value.len() + 7) & !7;
        put_u32(buf, off, atype);
        put_u32(buf, off + 4, total as u32);
        buf[off + 8] = 0;
        buf[off + 9] = 0;
        put_u16(buf, off + 10, 0);
        put_u16(buf, off + 12, 0);
        put_u16(buf, off + 14, 0);
        put_u32(buf, off + 16, value.len() as u32);
        put_u16(buf, off + 20, 24);
        buf[off + 24..off + 24 + value.len()].copy_from_slice(value);
        off + total
    }

    #[test]
    fn fixups_restore_and_reject_torn() {
        let mut r = blank_record();
        assert!(apply_fixups(&mut r, SECTOR));
        assert_eq!(u16_le(&r, 510), Some(0x1111));
        assert_eq!(u16_le(&r, 1022), Some(0x2222));
        let mut torn = blank_record();
        put_u16(&mut torn, 510, 0x0000);
        assert!(!apply_fixups(&mut torn, SECTOR));
    }

    #[test]
    fn parse_runlist_two_runs() {
        let raw = [0x11, 0x01, 0x0a, 0x11, 0x02, 0x05, 0x00];
        let runs = parse_runlist(&raw, 0);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].lcn, 10);
        assert_eq!(runs[0].clusters, 1);
        assert!(!runs[0].sparse);
        assert_eq!(runs[1].lcn, 15);
        assert_eq!(runs[1].clusters, 2);
        assert_eq!(runs[1].vcn, 1);
    }

    #[test]
    fn parse_sparse_run() {
        // length 4 clusters, sparse (offset size 0)
        let raw = [0x01, 0x04, 0x00];
        let runs = parse_runlist(&raw, 0);
        assert_eq!(runs.len(), 1);
        assert!(runs[0].sparse);
        assert_eq!(runs[0].clusters, 4);
        assert!(disk_offset_for_vcn(&runs, 1, 4096).is_none());
    }

    #[test]
    fn parse_file_with_stdinfo_filename_data() {
        let mut r = blank_record();
        assert!(apply_fixups(&mut r, SECTOR));
        let mut stdi = vec![0u8; 48];
        put_u64(
            &mut stdi,
            8,
            116_444_736_000_000_000 + 10_000_000 * 1_700_000_000,
        );
        put_u32(&mut stdi, 0x20, FILE_ATTR_ARCHIVE);
        let mut off = 0x38;
        off = write_resident(&mut r, off, ATTR_STANDARD_INFORMATION, &stdi);

        let name = "hello.txt";
        let mut fnm = vec![0u8; 66 + name.len() * 2];
        put_u64(&mut fnm, 0, 5);
        put_u64(&mut fnm, 40, 4096);
        put_u64(&mut fnm, 48, 100);
        put_u32(&mut fnm, 56, FILE_ATTR_ARCHIVE);
        fnm[64] = name.len() as u8;
        fnm[65] = 1;
        for (i, ch) in name.encode_utf16().enumerate() {
            put_u16(&mut fnm, 66 + i * 2, ch);
        }
        off = write_resident(&mut r, off, ATTR_FILE_NAME, &fnm);

        let data = b"abc";
        off = write_resident(&mut r, off, ATTR_DATA, data);
        put_u32(&mut r, off, ATTR_END);

        let parsed = parse_file_record(&r, 42).expect("parse");
        assert!(parsed.in_use);
        assert_eq!(parsed.record_number, 42);
        assert_eq!(parsed.logical_size, 3);
        assert_eq!(parsed.attributes & FILE_ATTR_ARCHIVE, FILE_ATTR_ARCHIVE);
        let n = parsed.primary_name().expect("name");
        assert_eq!(n.name, "hello.txt");
        assert_eq!(record_number_of(n.parent_ref), 5);
        assert_eq!(filetime_to_unix(parsed.modified_filetime), 1_700_000_000);
    }

    #[test]
    fn cloud_reparse_detected_without_opening_content() {
        let mut r = blank_record();
        assert!(apply_fixups(&mut r, SECTOR));
        let mut stdi = vec![0u8; 48];
        put_u32(
            &mut stdi,
            0x20,
            FILE_ATTR_ARCHIVE | FILE_ATTR_REPARSE_POINT | FILE_ATTR_RECALL_ON_DATA_ACCESS,
        );
        let mut off = 0x38;
        off = write_resident(&mut r, off, ATTR_STANDARD_INFORMATION, &stdi);

        let mut fnm = vec![0u8; 66 + 10];
        put_u64(&mut fnm, 0, 5);
        fnm[64] = 5;
        fnm[65] = 1;
        for (i, ch) in "cloud".encode_utf16().enumerate() {
            put_u16(&mut fnm, 66 + i * 2, ch);
        }
        off = write_resident(&mut r, off, ATTR_FILE_NAME, &fnm);

        let mut rep = vec![0u8; 8];
        put_u32(&mut rep, 0, 0x9000_101a); // CLOUD_1
        off = write_resident(&mut r, off, ATTR_REPARSE_POINT, &rep);
        put_u32(&mut r, off, ATTR_END);

        let parsed = parse_file_record(&r, 7).unwrap();
        assert!(is_cloud_placeholder(parsed.attributes, parsed.reparse_tag));
        assert!(!parsed.is_local_content());
        assert_eq!(parsed.reparse_tag, Some(0x9000_101a));
    }

    #[test]
    fn name_surrogate_junction_detected() {
        assert!(reparse_is_name_surrogate(IO_REPARSE_TAG_MOUNT_POINT));
        assert!(reparse_is_name_surrogate(IO_REPARSE_TAG_SYMLINK));
        assert!(!reparse_is_name_surrogate(IO_REPARSE_TAG_CLOUD));
        assert!(reparse_is_cloud(0x9000_001a));
        assert!(reparse_is_cloud(0x9000_f01a));
    }

    #[test]
    fn merge_extension_adds_filename() {
        let mut base = ParsedRecord {
            record_number: 10,
            in_use: true,
            sequence: 1,
            ..ParsedRecord::default()
        };
        base.attributes = FILE_ATTR_ARCHIVE;
        let mut ext = ParsedRecord {
            record_number: 99,
            in_use: true,
            base_ref: 10,
            ..ParsedRecord::default()
        };
        ext.names.push(FileNameAttr {
            parent_ref: 5,
            allocated_size: 0,
            real_size: 0,
            flags: FILE_ATTR_DIRECTORY,
            namespace: 1,
            name: "subdir".into(),
        });
        let mut map = HashMap::new();
        map.insert(10, base);
        map.insert(99, ext);
        let merged = merge_base_records(map);
        let b = merged.get(&10).unwrap();
        assert_eq!(b.primary_name().unwrap().name, "subdir");
    }

    #[test]
    fn directory_flag_from_record_header() {
        let mut r = blank_record();
        put_u16(&mut r, 0x16, 0x03); // in use + directory
        put_u16(&mut r, 510, 0xDEAD);
        put_u16(&mut r, 1022, 0xDEAD);
        assert!(apply_fixups(&mut r, SECTOR));
        put_u32(&mut r, 0x38, ATTR_END);
        let parsed = parse_file_record(&r, 5).unwrap();
        assert!(parsed.is_directory());
    }
    #[test]
    fn indexing_fixes_records_in_place_and_keeps_only_tree_metadata() {
        use super::super::volume::{VolumeGeometry, index_chunk};
        let geo = VolumeGeometry {
            bytes_per_sector: 512,
            bytes_per_cluster: 4096,
            bytes_per_file_record: 1024,
            mft_start_lcn: 0,
            mft_valid_data_length: 2048,
        };
        let mut record = blank_record();
        let off = write_resident(&mut record, 0x38, ATTR_ATTRIBUTE_LIST, &[1, 2, 3, 4]);
        put_u32(&mut record, off, ATTR_DATA);
        put_u32(&mut record, off + 4, 72);
        record[off + 8] = 1;
        put_u16(&mut record, off + 0x20, 64);
        put_u64(&mut record, off + 0x28, 4096);
        put_u64(&mut record, off + 0x30, 101);
        record[off + 64..off + 68].copy_from_slice(&[0x11, 1, 9, 0]);
        put_u32(&mut record, off + 72, ATTR_END);
        let parsed = parse_file_record(&record, 0).unwrap();
        assert_eq!(parsed.data_runs.len(), 1);
        assert!(parsed.attr_list_raw.is_some());

        let mut unused = blank_record();
        put_u16(&mut unused, 0x16, 0);
        let mut chunk = [unused, record.clone()].concat();
        let mut records = HashMap::new();
        index_chunk(&mut chunk, 10, &geo, &mut records).unwrap();
        assert_eq!(records.len(), 1);
        let parsed = &records[&11];
        assert_eq!(u16_le(&chunk, 1024 + 510), Some(0x1111));
        assert!(parsed.data_runs.is_empty() && parsed.attr_list_raw.is_none());
        assert_eq!((parsed.logical_size, parsed.allocated_size), (101, 4096));
        put_u16(&mut record, 510, 0);
        assert!(index_chunk(&mut record, 12, &geo, &mut records).is_err());
        assert!(!records.contains_key(&12));
        let mut damaged = blank_record();
        damaged[0..4].copy_from_slice(b"BAAD");
        assert!(index_chunk(&mut damaged, 13, &geo, &mut records).is_err());
        let mut truncated = blank_record();
        let end = write_resident(&mut truncated, 0x38, ATTR_FILE_NAME, &[0; 8]);
        put_u32(&mut truncated, end, ATTR_END);
        assert!(index_chunk(&mut truncated, 14, &geo, &mut records).is_err());
        assert_eq!(records.len(), 1);
    }
}
