//! 共用能力核对：排除路径、扩展名过滤、导出、暂停/停止、预设、便携、语言。
use dupclean_engine::config::{AppConfig, Preset};
use dupclean_engine::export::{export_csv, export_json, export_txt};
use dupclean_engine::i18n;
use dupclean_engine::model::ToolResult;
use dupclean_engine::progress::ScanControl;
use dupclean_engine::scan::{ScanRequest, ScanRunner, ToolKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn w(p: &Path, data: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn paths_of(r: &ToolResult) -> Vec<String> {
    let mut v = Vec::new();
    match r {
        ToolResult::Duplicates { groups, .. } => for g in groups { for f in &g.files { v.push(f.path.display().to_string()); } },
        ToolResult::Flat { items, .. } => for i in items { v.push(i.path.display().to_string()); },
        _ => {}
    }
    v.sort();
    v
}

#[test]
fn excluded_paths_all_tools() {
    dupclean_engine::init_czkawka_paths();
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    // duplicates across keep/ and skip/
    w(&r.join("dup/keep/a.txt"), b"dupdupdup");
    w(&r.join("dup/keep/b.txt"), b"dupdupdup");
    w(&r.join("dup/skip/c.txt"), b"dupdupdup");
    // empty files
    w(&r.join("ef/keep/e1.txt"), b"");
    w(&r.join("ef/skip/e2.txt"), b"");
    // empty folders
    std::fs::create_dir_all(r.join("ed/keep/empty1")).unwrap();
    std::fs::create_dir_all(r.join("ed/skip/empty2")).unwrap();
    // temp
    w(&r.join("tp/keep/x.tmp"), b"1");
    w(&r.join("tp/skip/y.tmp"), b"1");
    // big
    w(&r.join("bg/keep/big1.bin"), &vec![1; 9000]);
    w(&r.join("bg/skip/big2.bin"), &vec![1; 9999]);
    // bad names
    w(&r.join("bn/keep/A.TXT"), b"1");
    w(&r.join("bn/skip/B.TXT"), b"1");
    // invalid symlinks
    std::fs::create_dir_all(r.join("sl/keep")).unwrap();
    std::fs::create_dir_all(r.join("sl/skip")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/nonexistent/x", r.join("sl/keep/d1")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/nonexistent/x", r.join("sl/skip/d2")).unwrap();
    // bad extensions (core)
    std::fs::create_dir_all(r.join("be/keep")).unwrap();
    std::fs::create_dir_all(r.join("be/skip")).unwrap();
    image::RgbImage::from_pixel(16, 16, image::Rgb([9, 9, 9])).save(r.join("be/keep/k.png")).unwrap();
    std::fs::copy(r.join("be/keep/k.png"), r.join("be/keep/k.jpg")).unwrap();
    std::fs::copy(r.join("be/keep/k.png"), r.join("be/skip/s.jpg")).unwrap();

    let cases: Vec<(ToolKind, &str, &str)> = vec![
        (ToolKind::Duplicates, "dup", "skip/c.txt"),
        (ToolKind::EmptyFiles, "ef", "skip/e2.txt"),
        (ToolKind::EmptyFolders, "ed", "ed/skip"),
        (ToolKind::Temporary, "tp", "skip/y.tmp"),
        (ToolKind::BigFiles, "bg", "skip/big2.bin"),
        (ToolKind::BadNames, "bn", "skip/B.TXT"),
        #[cfg(unix)]
        (ToolKind::InvalidSymlinks, "sl", "skip/d2"),
        (ToolKind::BadExtensions, "be", "skip/s.jpg"),
    ];
    for (kind, sub, skip_suffix) in cases {
        let root = r.join(sub);
        let mut req = ScanRequest::default();
        req.tool = kind;
        req.included = vec![root.clone()];
        let base = ScanRunner::run(req.clone(), ScanControl::new(), None).unwrap();
        req.excluded = vec![root.join("skip")];
        let ex = ScanRunner::run(req, ScanControl::new(), None).unwrap();
        let bp = paths_of(&base);
        let ep = paths_of(&ex);
        let base_has = bp.iter().any(|p| p.ends_with(skip_suffix));
        let ex_has = ep.iter().any(|p| p.ends_with(skip_suffix));
        println!("EXCLUDE {:?}: baseline_has_skip={} excluded_has_skip={} base={:?} after={:?}", kind, base_has, ex_has,
            bp,
            ep);
    }
}

#[test]
fn extension_filters() {
    dupclean_engine::init_czkawka_paths();
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    w(&r.join("a1.txt"), b"same-txt"); w(&r.join("a2.txt"), b"same-txt");
    w(&r.join("b1.log"), b"same-log"); w(&r.join("b2.log"), b"same-log");
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![r.to_path_buf()];
    req.allowed_extensions = vec!["txt".into()];
    let res = ScanRunner::run(req.clone(), ScanControl::new(), None).unwrap();
    println!("EXT allow txt: {:?}", paths_of(&res));
    req.allowed_extensions.clear();
    req.excluded_extensions = vec!["log".into()];
    let res = ScanRunner::run(req, ScanControl::new(), None).unwrap();
    println!("EXT deny log: {:?}", paths_of(&res));

    let t = r.join("tmpfiles");
    w(&t.join("x.tmp"), b"1"); w(&t.join("y.bak"), b"1");
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Temporary;
    req.included = vec![t.clone()];
    req.excluded_extensions = vec!["bak".into()];
    let res = ScanRunner::run(req, ScanControl::new(), None).unwrap();
    println!("EXT temp deny bak: {:?}", paths_of(&res));
}

#[test]
fn exports() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    w(&r.join("a.txt"), b"dupdup"); w(&r.join("b.txt"), b"dupdup");
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![r.to_path_buf()];
    let res = ScanRunner::run(req, ScanControl::new(), None).unwrap();
    let t = r.join("o.txt"); let j = r.join("o.json"); let c = r.join("o.csv");
    export_txt(&res, &t).unwrap();
    export_json(&res, &j, true).unwrap();
    export_csv(&res, &c).unwrap();
    let js: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&j).unwrap()).unwrap();
    println!("EXPORT txt_has_a={} json_valid={} csv_has_b={}",
        std::fs::read_to_string(&t).unwrap().contains("a.txt"),
        js.to_string().contains("a.txt"),
        std::fs::read_to_string(&c).unwrap().contains("b.txt"));
}

#[test]
fn stop_and_pause() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    for i in 0..3000 { w(&r.join(format!("f{i}.tmp")), b"12345"); }
    // stop shortly after start (ScanRunner::run resets the control, so request it mid-scan)
    let ctl = ScanControl::new();
    { let c = ctl.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(2)); c.request_stop(); }); }
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Temporary;
    req.included = vec![r.to_path_buf()];
    let res = ScanRunner::run(req.clone(), ctl, None).unwrap();
    if let ToolResult::Flat { items, incomplete, .. } = &res {
        println!("STOP pre-requested: items={} incomplete={}", items.len(), incomplete);
    }
    // pause then resume
    let ctl = ScanControl::new();
    { let c = ctl.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(2)); c.request_pause(); }); }
    let c2 = ctl.clone();
    let req2 = req.clone();
    let h = std::thread::spawn(move || ScanRunner::run(req2, c2, None).unwrap());
    std::thread::sleep(Duration::from_millis(600));
    let finished_while_paused = h.is_finished();
    ctl.request_resume();
    let start = Instant::now();
    let res = h.join().unwrap();
    if let ToolResult::Flat { items, incomplete, .. } = &res {
        println!("PAUSE finished_while_paused={} after_resume items={} incomplete={} resume_wait={:?}", finished_while_paused, items.len(), incomplete, start.elapsed());
    }
}

#[test]
fn preset_portable_language() {
    let tmp = tempfile::tempdir().unwrap();
    let preset = Preset {
        name: "p1".into(),
        included: vec![PathBuf::from("/x")],
        excluded: vec![PathBuf::from("/y")],
        excluded_globs: vec![],
        reference: vec![],
        allowed_extensions: vec!["txt".into()],
        excluded_extensions: vec![],
        min_size: 1,
        max_size: u64::MAX,
        recursive: true,
        ..Default::default()
    };
    let mut cfg = AppConfig::default();
    cfg.portable_root = Some(tmp.path().to_path_buf());
    cfg.presets = vec![preset];
    cfg.language = "ja".into();
    std::fs::create_dir_all(cfg.config_dir()).unwrap();
    std::fs::write(cfg.config_dir().join("settings.json"), serde_json::to_string(&cfg).unwrap()).unwrap();
    let back: AppConfig = serde_json::from_str(&std::fs::read_to_string(tmp.path().join("config/settings.json")).unwrap()).unwrap();
    println!("PORTABLE config_dir={} cache_dir={} preset_loaded={} lang_saved={}", cfg.config_dir().display(), cfg.cache_dir().display(), back.presets.first().map(|p| p.name.clone()).unwrap_or_default(), back.language);
    let def = AppConfig::default();
    println!("DEFAULT config_dir={}", def.config_dir().display());

    i18n::set_language("zh-CN");
    let zh = i18n::t("btn.start");
    i18n::set_language("ja");
    let ja = i18n::t("btn.start");
    i18n::set_language("de");
    let de = i18n::t("nav.overview");
    i18n::set_language("zh-TW");
    let tw = i18n::t("btn.apply_rule");
    println!("LANG zh={} ja={} de_overview={} zhTW_apply={} supported={}", zh, ja, de, tw, dupclean_engine::config::SUPPORTED_LANGS.len());
}

#[test]
fn excluded_paths_core_and_disk() {
    dupclean_engine::init_czkawka_paths();
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    std::fs::write(r.join("a.txt"), vec![1u8; 1000]).unwrap();
    std::fs::create_dir_all(r.join("skip")).unwrap();
    std::fs::write(r.join("skip/b.txt"), vec![2u8; 5000]).unwrap();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::DiskUsage;
    req.included = vec![r.to_path_buf()];
    let base = ScanRunner::run(req.clone(), ScanControl::new(), None).unwrap();
    req.excluded = vec![r.join("skip")];
    let ex = ScanRunner::run(req, ScanControl::new(), None).unwrap();
    if let (ToolResult::DiskUsage { root: b, .. }, ToolResult::DiskUsage { root: e, .. }) = (&base, &ex) {
        println!("EXCLUDE DiskUsage: base_logical={} base_children={} after_logical={} after_children={:?}",
            b.logical_size, b.children.len(), e.logical_size, e.children.iter().map(|c| c.name.clone()).collect::<Vec<_>>());
    }
}
