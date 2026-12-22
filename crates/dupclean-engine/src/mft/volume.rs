//! Open an NTFS volume and stream $MFT FILE records.
//! Windows-only I/O. Parsing lives in `parse` and is tested on all targets.

use super::parse::ParsedRecord;
#[cfg(windows)]
use super::parse::{Run, merge_base_records, parse_file_record};
#[cfg(any(windows, test))]
use super::parse::{apply_fixups, parse_index_record};
use crate::progress::ScanControl;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct VolumeGeometry {
    pub bytes_per_sector: u64,
    pub bytes_per_cluster: u64,
    pub bytes_per_file_record: u64,
    pub mft_start_lcn: u64,
    pub mft_valid_data_length: u64,
}

#[derive(Debug)]
pub struct MftIndex {
    pub volume_root: PathBuf,
    pub geometry: VolumeGeometry,
    pub records: HashMap<u64, ParsedRecord>,
}

/// Drive root like X:\\ from any path on that volume.
pub fn volume_root_of(path: &Path) -> Option<PathBuf> {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        let letter = bytes[0];
        if letter.is_ascii_alphabetic() {
            let root = PathBuf::from(format!("{}:\\", (letter as char).to_ascii_uppercase()));
            return Some(root);
        }
    }
    None
}

/// Fix up the read buffer in place. An unreadable active record could make
/// its parent look empty, so decline the index and use the normal walk.
#[cfg(any(windows, test))]
pub(super) fn index_chunk(
    chunk: &mut [u8],
    first_record: u64,
    geo: &VolumeGeometry,
    records: &mut HashMap<u64, ParsedRecord>,
) -> io::Result<()> {
    for (i, rec) in chunk
        .chunks_exact_mut(geo.bytes_per_file_record as usize)
        .enumerate()
    {
        if rec.starts_with(b"BAAD") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "damaged FILE record",
            ));
        }
        if !rec.starts_with(b"FILE") || rec.get(0x16).is_none_or(|flags| flags & 1 == 0) {
            continue;
        }
        let num = first_record + i as u64;
        if !apply_fixups(rec, geo.bytes_per_sector as usize) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid FILE fixup",
            ));
        }
        let parsed = parse_index_record(rec, num)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid FILE record"))?;
        records.insert(num, parsed);
    }
    Ok(())
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::time::{Duration, Instant};

    #[repr(C)]
    struct NtfsVolumeDataBuffer {
        volume_serial_number: u64,
        number_sectors: i64,
        total_clusters: i64,
        free_clusters: i64,
        total_reserved: i64,
        bytes_per_sector: u32,
        bytes_per_cluster: u32,
        bytes_per_file_record_segment: u32,
        clusters_per_file_record_segment: u32,
        mft_valid_data_length: i64,
        mft_start_lcn: i64,
        mft2_start_lcn: i64,
        mft_zone_start: i64,
        mft_zone_end: i64,
    }

    const FSCTL_GET_NTFS_VOLUME_DATA: u32 = 0x0009_0064;

    fn last_err() -> io::Error {
        io::Error::last_os_error()
    }

    pub fn open_volume(volume_root: &Path) -> io::Result<(File, VolumeGeometry)> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };
        use windows_sys::Win32::System::IO::DeviceIoControl;

        let letter = volume_root
            .to_string_lossy()
            .chars()
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty volume"))?;
        let path = format!(r"\\.\{}:", letter);
        let mut wide: Vec<u16> = std::ffi::OsStr::new(&path).encode_wide().collect();
        wide.push(0);

        let handle: HANDLE = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(last_err());
        }
        let file = unsafe { File::from_raw_handle(handle as _) };

        let mut geo_buf = NtfsVolumeDataBuffer {
            volume_serial_number: 0,
            number_sectors: 0,
            total_clusters: 0,
            free_clusters: 0,
            total_reserved: 0,
            bytes_per_sector: 0,
            bytes_per_cluster: 0,
            bytes_per_file_record_segment: 0,
            clusters_per_file_record_segment: 0,
            mft_valid_data_length: 0,
            mft_start_lcn: 0,
            mft2_start_lcn: 0,
            mft_zone_start: 0,
            mft_zone_end: 0,
        };
        let mut returned = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle() as HANDLE,
                FSCTL_GET_NTFS_VOLUME_DATA,
                std::ptr::null(),
                0,
                &mut geo_buf as *mut _ as *mut _,
                std::mem::size_of::<NtfsVolumeDataBuffer>() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "FSCTL_GET_NTFS_VOLUME_DATA failed (not NTFS or denied)",
            ));
        }
        if geo_buf.bytes_per_cluster == 0 || geo_buf.bytes_per_file_record_segment == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "bad NTFS geometry",
            ));
        }
        let geometry = VolumeGeometry {
            bytes_per_sector: geo_buf.bytes_per_sector as u64,
            bytes_per_cluster: geo_buf.bytes_per_cluster as u64,
            bytes_per_file_record: geo_buf.bytes_per_file_record_segment as u64,
            mft_start_lcn: geo_buf.mft_start_lcn as u64,
            mft_valid_data_length: geo_buf.mft_valid_data_length as u64,
        };
        Ok((file, geometry))
    }

    fn read_exact_at(file: &mut File, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(buf)
    }

    fn mft_runs_from_record0(file: &mut File, geo: &VolumeGeometry) -> io::Result<Vec<Run>> {
        let rec_size = geo.bytes_per_file_record as usize;
        let mut rec = vec![0u8; rec_size];
        let offset = geo.mft_start_lcn.saturating_mul(geo.bytes_per_cluster);
        read_exact_at(file, offset, &mut rec)?;
        if !apply_fixups(&mut rec, geo.bytes_per_sector as usize) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "$MFT record 0 fixup failed",
            ));
        }
        let parsed = parse_file_record(&rec, 0).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "$MFT record 0 parse failed")
        })?;
        if !parsed.data_runs.is_empty() {
            return Ok(parsed.data_runs);
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "$MFT data runs missing in record 0 (attribute list not followed)",
        ))
    }

    pub fn load_mft_index(volume_root: &Path, control: &ScanControl) -> io::Result<MftIndex> {
        read_mft_index(volume_root, control, None)
    }

    pub(in crate::mft) fn read_mft_index(
        volume_root: &Path,
        control: &ScanControl,
        mut live: Option<&mut crate::mft::stream::LiveRead<'_>>,
    ) -> io::Result<MftIndex> {
        // Emit before open/read so the UI is not blank for the first several seconds.
        control.set_processed(0);
        control.set_total(0);
        control.emit_progress("mft", Some(volume_root.to_path_buf()), "reading MFT");

        let (mut file, geo) = open_volume(volume_root)?;
        control.emit_progress("mft", Some(volume_root.to_path_buf()), "reading MFT");
        let runs = mft_runs_from_record0(&mut file, &geo)?;
        let rec_size = geo.bytes_per_file_record as usize;
        let total_bytes = if geo.mft_valid_data_length > 0 {
            geo.mft_valid_data_length as u64
        } else {
            runs.iter()
                .map(|r| r.clusters.saturating_mul(geo.bytes_per_cluster))
                .sum()
        };
        let total_records = total_bytes / geo.bytes_per_file_record.max(1);
        control.set_total(total_records);
        control.emit_progress("mft", Some(volume_root.to_path_buf()), "reading MFT");

        let chunk_clusters = (4 * 1024 * 1024 / geo.bytes_per_cluster.max(1)).max(1);
        let mut raw_map = HashMap::new();
        let mut chunk = vec![0u8; (chunk_clusters * geo.bytes_per_cluster) as usize];
        let mut last_progress = Instant::now() - Duration::from_secs(1);
        let mut processed = 0u64;
        let progress_path = |live: &Option<&mut crate::mft::stream::LiveRead<'_>>| {
            live.as_ref().map_or_else(|| volume_root.to_owned(), |s| s.current_path())
        };

        for run in &runs {
            if processed >= total_records {
                break;
            }
            if run.sparse
                || run.vcn * geo.bytes_per_cluster != processed * geo.bytes_per_file_record
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "incomplete MFT runs",
                ));
            }
            let mut cluster = 0u64;
            while cluster < run.clusters && processed < total_records {
                control.wait_if_paused();
                if control.is_stop_requested() {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "MFT scan stopped",
                    ));
                }
                let take = (run.clusters - cluster).min(chunk_clusters);
                let byte_len = (take * geo.bytes_per_cluster) as usize;
                if !byte_len.is_multiple_of(rec_size) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "split MFT record",
                    ));
                }
                let disk_off = (run.lcn + cluster) * geo.bytes_per_cluster;
                read_exact_at(&mut file, disk_off, &mut chunk[..byte_len])?;
                let count = (byte_len / rec_size).min((total_records - processed) as usize);
                index_chunk(
                    &mut chunk[..count * rec_size],
                    processed,
                    &geo,
                    &mut raw_map,
                )?;
                if let Some(stream) = live.as_mut() {
                    stream.chunk(&raw_map, processed..processed + count as u64, control)?;
                }
                // Count the table slots read, including unused records.
                processed += count as u64;
                if last_progress.elapsed() >= Duration::from_millis(150) {
                    last_progress = Instant::now();
                    control.report_at(
                        "mft",
                        processed,
                        Some(progress_path(&live)),
                        "reading MFT",
                    );
                }
                cluster += take;
            }
        }

        if processed != total_records {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "incomplete MFT"));
        }
        control.report_at(
            "mft",
            processed,
            Some(progress_path(&live)),
            "reading MFT",
        );

        let records = merge_base_records(raw_map);
        Ok(MftIndex {
            volume_root: volume_root.to_path_buf(),
            geometry: geo,
            records,
        })
    }
}

#[cfg(windows)]
pub use win::load_mft_index;
#[cfg(windows)]
pub(super) use win::read_mft_index;

#[cfg(not(windows))]
pub fn load_mft_index(_volume_root: &Path, _control: &ScanControl) -> io::Result<MftIndex> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "NTFS $MFT reading is only implemented on Windows",
    ))
}
