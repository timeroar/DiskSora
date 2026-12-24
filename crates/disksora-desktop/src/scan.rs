use crate::{disk::Disk, results::Results};
use crossbeam_channel::{Receiver, bounded, unbounded};
use disksora_engine::{
    ProgressEvent, ScanControl, ScanRequest, ScanRunner, ToolKind,
    config::{AppConfig, Preset},
    tools::{big_files::BigMode, free_space::FreeSpaceBundle, space_tree::SpaceTree},
};
use parking_lot::Mutex;
use std::{collections::HashMap, path::PathBuf, sync::Arc, thread};

pub struct Job {
    pub control: ScanControl,
    pub mft_denied: bool,
    pub return_to_list: bool,
    pub progress: Option<ProgressEvent>,
    tree: Arc<Mutex<SpaceTree>>,
    bundle: Arc<Mutex<FreeSpaceBundle>>,
    seen: u64,
    last_preview: std::time::Instant,
    pub preview: Vec<(PathBuf, u64, String)>,
    pub tool: ToolKind,
    pub events: Receiver<ProgressEvent>,
    pub done: Receiver<anyhow::Result<Batch>>,
}
pub struct Batch {
    pub disk: Option<Disk>,
    pub results: HashMap<ToolKind, Results>,
}
pub fn request(tool: ToolKind, p: &Preset, config: &AppConfig) -> ScanRequest {
    let mut req = ScanRequest {
        included: p.included.clone(),
        excluded: p
            .excluded
            .iter()
            .cloned()
            .chain(p.excluded_globs.iter().map(PathBuf::from))
            .collect(),
        reference: p.reference.clone(),
        tool,
        recursive: p.recursive,
        use_cache: config.use_cache,
        duplicate: p.duplicate.clone(),
        empty_files: p.empty_files.clone(),
        bad_names: p.bad_names.clone(),
        big_mode: if p.big_mode.eq_ignore_ascii_case("smallest") {
            BigMode::Smallest
        } else {
            BigMode::Biggest
        },
        big_count: p.big_count.max(1),
        allowed_extensions: p.allowed_extensions.clone(),
        excluded_extensions: p.excluded_extensions.clone(),
        similar_images: p.similar_images.clone(),
        similar_videos: p.similar_videos.clone(),
        same_music: p.same_music.clone(),
        broken_files: p.broken_files.clone(),
        exif: p.exif.clone(),
        video_optimizer: p.video_optimizer.clone(),
        disk_usage: p.disk_usage.clone(),
        ..Default::default()
    };
    req.duplicate.min_size = p.min_size.max(1);
    req.duplicate.max_size = p.max_size;
    req.duplicate.hide_hard_links = config.hide_hard_links;
    if !p.temp_suffixes.is_empty() {
        req.temp_suffixes = p.temp_suffixes.clone();
    }
    req
}

impl Job {
    pub fn covers(&self, tool: ToolKind) -> bool {
        self.tool == tool || (tool.is_free_space() && self.tool.is_free_space())
    }
    fn is_duplicate_scan(&self) -> bool {
        matches!(
            self.tool,
            ToolKind::Duplicates
                | ToolKind::SimilarImages
                | ToolKind::SimilarVideos
                | ToolKind::SameMusic
        )
    }
    pub fn waiting_for_preview(&self, current: Option<ToolKind>) -> bool {
        current == Some(self.tool) && self.is_duplicate_scan() && self.preview.is_empty()
    }
    pub fn on_page_change(&mut self) {
        self.return_to_list = false;
        // Only the shared space scan can show different lists for the same job.
        // Single-tool snapshots are consumed once, so keep them until replaced.
        if self.tool.is_free_space() {
            self.preview.clear();
        }
    }
    pub fn stage_label(&self) -> String {
        if self.control.is_stop_requested() {
            return disksora_engine::i18n::t("task.stopping");
        }
        if self.control.is_pause_requested() {
            return disksora_engine::i18n::t("label.paused");
        }
        let Some(e) = &self.progress else {
            return disksora_engine::i18n::t("stage.start");
        };
        if self.tool.is_free_space()
            || self.tool == ToolKind::BrokenFiles
            || self.is_duplicate_scan()
            || e.message.is_empty()
        {
            crate::labels::stage_label(&e.stage)
        } else {
            e.message.clone()
        }
    }
    pub fn progress_count(&self) -> u64 {
        match &self.progress {
            Some(e) if !self.control.is_pause_requested() => e.processed,
            _ => self.control.processed(),
        }
    }
    pub fn elapsed_label(&self) -> String {
        let time = self.control.active_elapsed_ms() / 1000;
        format!("{:02}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60)
    }
    pub fn refresh_disk(&self, disk: &mut Disk, selected: &mut Option<usize>) -> bool {
        self.tree
            .try_lock()
            .is_some_and(|tree| disk.refresh(&tree, selected))
    }
    pub fn preview(&mut self, tool: ToolKind) -> bool {
        if tool == ToolKind::DiskUsage
            || !self.covers(tool)
            || self.last_preview.elapsed().as_millis() < 400
        {
            return false;
        }
        self.last_preview = std::time::Instant::now();
        let next = if tool.is_free_space() {
            self.bundle
                .try_lock()
                .and_then(|mut b| b.take_live_list(tool))
        } else {
            self.control.take_live_if_newer(&mut self.seen)
        };
        if let Some(data) = next {
            use disksora_engine::ToolResult;
            self.preview = match &data {
                ToolResult::Duplicates { groups, .. } => groups
                    .iter()
                    .flat_map(|g| g.files.iter())
                    .take(64)
                    .map(|f| (f.path.clone(), f.size, String::new()))
                    .collect(),
                ToolResult::Flat { items, .. } => items
                    .iter()
                    .take(64)
                    .map(|f| (f.path.clone(), f.size, f.extra.clone()))
                    .collect(),
                _ => Vec::new(),
            };
            thread::spawn(move || drop(data));
            return true;
        }
        false
    }
    pub fn start(mut req: ScanRequest) -> Self {
        let tool = req.tool;
        let (tx, events) = unbounded();
        let (finish, done) = bounded(1);
        let control = ScanControl::new();
        let tree = Arc::new(Mutex::new(SpaceTree::default()));
        let bundle = Arc::new(Mutex::new(FreeSpaceBundle::default()));
        if tool.is_free_space() {
            req.defer_disk_tree = true;
            req.big_space = Some(tree.clone());
            req.free_space_out = Some(bundle.clone());
        }
        let opts = req.disk_usage.clone();
        let run: Box<dyn FnOnce() -> anyhow::Result<disksora_engine::ToolResult> + Send> =
            if tool == ToolKind::BrokenFiles {
                control.reset();
                let ctl = control.clone();
                Box::new(move || crate::broken_worker::run(req, ctl, tx))
            } else {
                Box::new(ScanRunner::prepare(req, control.clone(), Some(tx)))
            };
        let observed = (tree.clone(), bundle.clone());
        thread::spawn(move || {
            let result = run().map(|primary| {
                let mut results = HashMap::from([(tool, Results::new(primary))]);
                let disk = if tool.is_free_space() {
                    let mut other = std::mem::take(&mut *bundle.lock());
                    for &page in ToolKind::all() {
                        if page != tool
                            && let Some(data) = other.take_result(page)
                        {
                            results.insert(page, Results::new(data));
                        }
                    }
                    let mut tree = std::mem::take(&mut *tree.lock());
                    if opts.filters_types() {
                        tree.apply_types(&opts);
                    }
                    Some(Disk::with_options(tree, &opts))
                } else {
                    None
                };
                Batch { disk, results }
            });
            let _ = finish.send(result);
        });
        Self {
            control,
            mft_denied: false,
            return_to_list: tool.is_free_space() && tool != ToolKind::DiskUsage,
            progress: None,
            tool,
            events,
            done,
            tree: observed.0,
            bundle: observed.1,
            seen: 0,
            last_preview: std::time::Instant::now(),
            preview: vec![],
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if matches!(
            self.control.state(),
            disksora_engine::ScanState::Paused | disksora_engine::ScanState::Running
        ) {
            self.control.request_stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_scan_preserves_reference() {
        let dir = tempfile::tempdir().unwrap();
        let keep = dir.path().join("reference");
        std::fs::create_dir(&keep).unwrap();
        std::fs::write(keep.join("original.dat"), [1u8; 8192]).unwrap();
        let copy = dir.path().join("copy.dat");
        std::fs::write(&copy, [1u8; 8192]).unwrap();
        std::fs::write(dir.path().join("different.dat"), [2u8; 8192]).unwrap();
        let p = Preset {
            included: vec![dir.path().to_owned()],
            reference: vec![keep],
            ..Default::default()
        };
        let job = Job::start(request(ToolKind::Duplicates, &p, &AppConfig::default()));
        let batch = job
            .done
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
            .unwrap();
        let result = &batch.results[&ToolKind::Duplicates];
        assert_eq!(result.files, 2);
        let plan = result
            .plan(disksora_engine::CleanDestination::RecycleBin, &p)
            .unwrap();
        assert_eq!(plan.paths, vec![copy]);
    }
    #[test]
    fn tools_have_distinct_labels() {
        let mut keys = std::collections::HashSet::new();
        for &k in ToolKind::all() {
            let id = crate::ui::tool_id(k);
            assert!(keys.insert(id));
            assert_ne!(crate::ui::title(k), format!("tool.{id}"));
        }
        assert_eq!(keys.len(), 15);
    }
    #[test]
    #[ignore = "set DISKSORA_BENCH_DIR to an isolated read-only fixture"]
    fn measure_shared_disk_scan() {
        let root = PathBuf::from(std::env::var_os("DISKSORA_BENCH_DIR").unwrap());
        assert!(root.is_dir());
        let p = Preset {
            included: vec![root],
            ..Default::default()
        };
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let job = Job::start(request(ToolKind::DiskUsage, &p, &AppConfig::default()));
            let mut view = Disk::live(&p.disk_usage);
            let batch = loop {
                match job.done.recv_timeout(std::time::Duration::from_millis(110)) {
                    Ok(r) => break r.unwrap(),
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                        job.refresh_disk(&mut view, &mut None);
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            let disk = batch.disk.unwrap();
            let stages: std::collections::BTreeSet<_> =
                job.events.try_iter().map(|e| e.stage).collect();
            eprintln!(
                "scan ms={} nodes={} size={} big={} temporary={} empty={} folders={} stages={:?}",
                start.elapsed().as_millis(),
                disk.tree.nodes.len(),
                disk.tree.nodes[0].size,
                batch.results[&ToolKind::BigFiles].files,
                batch.results[&ToolKind::Temporary].files,
                batch.results[&ToolKind::EmptyFiles].files,
                batch.results[&ToolKind::EmptyFolders].files,
                stages
            );
        }
    }

    // An elevated runner could otherwise read the entire host volume for a tiny fixture.
    fn start_fixture_scan(tool: ToolKind, preset: &Preset) -> Job {
        let mut req = request(tool, preset, &AppConfig::default());
        req.prefer_mft = false;
        Job::start(req)
    }

    fn publish_preview_group(control: &ScanControl) {
        let files = ["first.png", "second.png"].map(|name| disksora_engine::FileItem {
            path: name.into(),
            size: 42,
            modified: 0,
            hash: None,
            hardlink_id: None,
            is_reference: false,
            suggested_keep: false,
        });
        control.publish_live(disksora_engine::ToolResult::Duplicates {
            groups: vec![disksora_engine::reclaim::finalize_group(files.into())],
            incomplete: true,
        });
    }

    #[test]
    fn image_progress_yields_to_the_first_preview_and_survives_navigation() {
        use ToolKind::*;
        let dir = tempfile::tempdir().unwrap();
        let p = Preset {
            included: vec![dir.path().to_owned()],
            ..Default::default()
        };
        let mut req = request(SimilarImages, &p, &AppConfig::default());
        req.use_cache = false;
        let mut job = Job::start(req);
        job.done
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
            .unwrap();
        assert!(job.waiting_for_preview(Some(SimilarImages)));
        job.on_page_change();
        assert!(!job.waiting_for_preview(None));
        assert!(!job.waiting_for_preview(Some(SimilarVideos)));
        job.on_page_change();
        assert!(job.waiting_for_preview(Some(SimilarImages)));

        publish_preview_group(&job.control);
        job.last_preview -= std::time::Duration::from_secs(1);
        assert!(job.preview(SimilarImages));
        assert!(!job.waiting_for_preview(Some(SimilarImages)));
        job.on_page_change();
        job.on_page_change();
        job.last_preview -= std::time::Duration::from_secs(1);
        assert!(!job.preview(SimilarImages));
        assert_eq!(job.preview[0].0, PathBuf::from("first.png"));
        assert!(!job.waiting_for_preview(Some(SimilarImages)));
    }

    #[test]
    fn navigation_preserves_consumed_previews_until_replaced() {
        use ToolKind::*;
        for tool in [SimilarVideos, SameMusic, Duplicates] {
            // Feed the live channel directly without starting a media scan or requiring FFmpeg.
            let mut job = Job {
                tool,
                control: ScanControl::new(),
                mft_denied: false,
                return_to_list: false,
                progress: None,
                tree: Default::default(),
                bundle: Default::default(),
                seen: 0,
                last_preview: std::time::Instant::now() - std::time::Duration::from_secs(1),
                preview: vec![],
                events: crossbeam_channel::never(),
                done: crossbeam_channel::never(),
            };
            assert!(job.waiting_for_preview(Some(tool)));
            assert!(!job.waiting_for_preview(None));
            assert!(!job.waiting_for_preview(Some(SimilarImages)));
            publish_preview_group(&job.control);
            assert!(job.preview(tool));
            assert_eq!(job.preview.len(), 2);
            let displayed = job.preview.clone();

            job.on_page_change();
            job.on_page_change();
            job.last_preview -= std::time::Duration::from_secs(1);
            assert!(!job.preview(tool));
            assert_eq!(job.preview, displayed, "{tool:?}");
            assert!(!job.waiting_for_preview(Some(tool)));
        }
    }

    #[test]
    fn disk_preview_never_reduces_the_live_tree_to_a_flat_list() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..80 {
            let folder = dir.path().join(i.to_string());
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join("data"), [1, 2, 3]).unwrap();
        }
        let p = Preset {
            included: vec![dir.path().to_owned()],
            ..Default::default()
        };
        let mut job = start_fixture_scan(ToolKind::DiskUsage, &p);
        let disk = job.done.recv().unwrap().unwrap().disk.unwrap();
        *job.tree.lock() = disk.tree;
        let mut view = Disk::live(&p.disk_usage);
        let mut selected = None;
        assert!(job.refresh_disk(&mut view, &mut selected));
        assert_eq!(view.rows.len(), 80);
        assert!(!view.parts.is_empty());
        let id = view.rows[70].0;
        view.toggle(id);
        assert!(job.refresh_disk(&mut view, &mut selected));
        assert!(view.groups.contains_key(&id));
        assert_eq!(view.path(id), job.tree.lock().path(id));
        assert_eq!(Arc::strong_count(&job.tree.lock().nodes), 1);
        assert!(!job.refresh_disk(&mut view, &mut selected));
        let guard = job.tree.lock();
        assert!(!job.refresh_disk(&mut view, &mut selected));
        drop(guard);
        job.last_preview -= std::time::Duration::from_secs(1);
        job.preview(ToolKind::DiskUsage);
        assert_eq!(
            job.preview.len(),
            0,
            "disk must use the interactive tree, not root names"
        );
    }
    #[test]
    fn saved_compound_extensions_match_individual_files() {
        use ToolKind::*;
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "b.png", "c.tmp", "d.txt"] {
            std::fs::write(dir.path().join(name), [1; 10]).unwrap();
        }
        let p = Preset {
            included: vec![dir.path().to_owned()],
            allowed_extensions: vec!["*.jpg; .PNG，tmp".into()],
            excluded_extensions: vec!["log, tmp".into()],
            ..Default::default()
        };
        let job = start_fixture_scan(Temporary, &p);
        let batch = job.done.recv().unwrap().unwrap();
        assert_eq!(batch.results[&BigFiles].files, 2);
        assert_eq!(batch.results[&Temporary].files, 1);
    }

    #[test]
    fn non_recursive_shared_scan_stops_at_the_selected_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("top.bin"), [1; 7]).unwrap();
        std::fs::write(dir.path().join("nested/deep.tmp"), [2; 18]).unwrap();
        let p = Preset {
            included: vec![dir.path().to_owned()],
            recursive: false,
            ..Default::default()
        };
        let job = start_fixture_scan(ToolKind::Temporary, &p);
        let batch = job.done.recv().unwrap().unwrap();
        assert_eq!(batch.results[&ToolKind::BigFiles].files, 1);
        assert_eq!(batch.results[&ToolKind::Temporary].files, 0);
        assert_eq!(batch.disk.unwrap().tree.nodes[0].size, 7);
    }

    #[test]
    fn big_range_is_applied_before_ranking_without_hiding_other_tools() {
        let dir = tempfile::tempdir().unwrap();
        for (name, size) in [("a.tmp", 2), ("b.png", 10), ("c.txt", 80), ("d.dat", 0)] {
            std::fs::write(dir.path().join(name), vec![1; size]).unwrap();
        }
        let p = Preset {
            included: vec![dir.path().to_owned()],
            big_count: 1,
            min_size: 10,
            max_size: 10,
            ..Default::default()
        };
        let batch = start_fixture_scan(ToolKind::DiskUsage, &p)
            .done
            .recv()
            .unwrap()
            .unwrap();
        assert_eq!(
            batch.results[&ToolKind::BigFiles].entry(0).unwrap().bytes,
            10
        );
        assert_eq!(batch.results[&ToolKind::Temporary].files, 1);
        assert_eq!(batch.results[&ToolKind::EmptyFiles].files, 1);
        assert_eq!(batch.disk.unwrap().tree.nodes[0].size, 92);
    }

    #[test]
    fn every_space_entry_point_delivers_all_lists_after_preview() {
        use ToolKind::*;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("nested/empty")).unwrap();
        std::fs::write(root.join("nested/archive.bin"), [7; 4096]).unwrap();
        std::fs::write(root.join("foo.tmp"), [7; 18]).unwrap();
        std::fs::write(root.join("zero.txt"), []).unwrap();
        let p = Preset {
            included: vec![root.to_owned()],
            ..Default::default()
        };
        for &origin in disksora_engine::tools::free_space::free_space_tools() {
            let mut job = start_fixture_scan(origin, &p);
            assert_eq!(job.return_to_list, origin != DiskUsage);
            assert!(!job.waiting_for_preview(Some(origin)));
            job.on_page_change();
            assert!(!job.return_to_list);
            for &page in disksora_engine::tools::free_space::free_space_tools() {
                job.last_preview -= std::time::Duration::from_secs(1);
                job.preview(page);
            }
            let batch = job
                .done
                .recv_timeout(std::time::Duration::from_secs(30))
                .unwrap()
                .unwrap();
            assert!(
                !job.events.try_iter().any(|event| event.stage == "mft"),
                "{origin:?} attempted to read the host volume for a temporary fixture"
            );
            assert_eq!(batch.results.len(), 5);
            assert_eq!(batch.disk.unwrap().tree.nodes[0].size, 4114);
            for (page, count, name) in [
                (BigFiles, 2, "archive.bin"),
                (Temporary, 1, "foo.tmp"),
                (EmptyFiles, 1, "zero.txt"),
                (EmptyFolders, 1, "empty"),
            ] {
                let tab = crate::Page::Scan(page);
                assert!(tab.available_or_disk(&batch.results) == tab);
                let r = &batch.results[&page];
                assert_eq!(r.files, count, "{origin:?} -> {page:?}");
                assert!(r.entry(0).unwrap().path.ends_with(name));
            }
        }
    }

    #[test]
    fn shared_scan_and_navigation() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub/test.bin"), [1; 512]).unwrap();
        std::fs::write(dir.path().join("zero"), []).unwrap();
        let p = Preset {
            included: vec![dir.path().to_owned()],
            ..Default::default()
        };
        let job = start_fixture_scan(ToolKind::DiskUsage, &p);
        let batch = job
            .done
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
            .unwrap();
        assert_eq!(batch.results.len(), 5);
        assert_eq!(batch.results[&ToolKind::EmptyFiles].files, 1);
        let mut disk = batch.disk.unwrap();
        assert!(disk.is_group(0));
        let sub = disk.rows[1].0;
        assert_eq!(disk.hit(0.5, 0.5, false), Some(sub));
        assert_eq!(disk.hit(0., -0.35, true), Some(sub));
        disk.toggle(sub);
        assert_eq!(disk.rows.len(), 3);
        disk.focus(sub);
        assert_eq!(disk.rows.len(), 1);
        assert_eq!(disk.share(0), 1.);
        disk.expanded_files.insert(sub);
        disk.rebuild();
        assert_eq!(disk.share(1), 1.);
    }
}
