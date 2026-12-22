use disksora_engine::ScanControl;
use disksora_engine::tools::disk_usage::{
    detail_group_ratio, fill_sunburst_outer_edge, layout_sunburst, paint_sunburst_rgba,
    scan_disk_usage,
};
use disksora_engine::tools::options::DiskUsageOptions;
fn disk_sample() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("nested/deep")).unwrap();
    for file in ["root.bin", "nested/child.bin", "nested/deep/leaf.bin"] {
        std::fs::write(dir.path().join(file), [7; 1024]).unwrap();
    }
    dir
}

fn prepare(sectors: &mut Vec<disksora_engine::tools::disk_usage::SunburstSector>) {
    let max_outer = sectors.iter().map(|s| s.outer_r).fold(0.0_f32, f32::max);
    let hole = sectors.iter().map(|s| s.inner_r).fold(f32::MAX, f32::min);
    let target = 0.98_f32;
    if max_outer > hole + 0.01 && max_outer < target - 0.005 {
        let k = (target - hole) / (max_outer - hole);
        for s in sectors.iter_mut() {
            s.inner_r = hole + (s.inner_r - hole) * k;
            s.outer_r = hole + (s.outer_r - hole) * k;
        }
    }
    fill_sunburst_outer_edge(sectors, 0.98);
}

#[test]
fn sunburst_outer_edge_is_uniform_after_fill() {
    let control = ScanControl::default();
    let dir = disk_sample();
    let (node, _) = scan_disk_usage(dir.path(), &control).unwrap();
    let mut sectors = Vec::new();
    let opts = DiskUsageOptions::default();
    layout_sunburst(&node, 6, detail_group_ratio(&opts), &mut sectors);
    assert!(!sectors.is_empty());
    prepare(&mut sectors);
    let mut max_at_angle = Vec::new();
    for i in 0..72 {
        let ang = (i as f32) * std::f32::consts::TAU / 72.0;
        let mut outer = 0.0_f32;
        for s in &sectors {
            let mut span = s.end_angle - s.start_angle;
            if span < 0.0 {
                span += std::f32::consts::TAU;
            }
            let mut d = ang - s.start_angle;
            while d < 0.0 {
                d += std::f32::consts::TAU;
            }
            while d >= std::f32::consts::TAU {
                d -= std::f32::consts::TAU;
            }
            if d <= span + 1e-3 {
                outer = outer.max(s.outer_r);
            }
        }
        if outer > 0.0 {
            max_at_angle.push(outer);
        }
    }
    let mn = max_at_angle.iter().cloned().fold(f32::MAX, f32::min);
    let mx = max_at_angle.iter().cloned().fold(0.0, f32::max);
    assert!(
        (mx - mn) < 0.02,
        "outer edge should be nearly uniform, got min={mn} max={mx}"
    );
    assert!(mx > 0.95);
    let img = paint_sunburst_rgba(&sectors, 512);
    assert_eq!(img.len(), 512 * 512 * 4);
}

#[test]
fn sunburst_before_fill_has_uneven_outer() {
    let control = ScanControl::default();
    let dir = disk_sample();
    let (node, _) = scan_disk_usage(dir.path(), &control).unwrap();
    let mut sectors = Vec::new();
    let opts = DiskUsageOptions::default();
    layout_sunburst(&node, 6, detail_group_ratio(&opts), &mut sectors);
    let max_outer = sectors.iter().map(|s| s.outer_r).fold(0.0_f32, f32::max);
    let hole = sectors.iter().map(|s| s.inner_r).fold(f32::MAX, f32::min);
    let target = 0.98_f32;
    if max_outer > hole + 0.01 && max_outer < target - 0.005 {
        let k = (target - hole) / (max_outer - hole);
        for s in sectors.iter_mut() {
            s.inner_r = hole + (s.inner_r - hole) * k;
            s.outer_r = hole + (s.outer_r - hole) * k;
        }
    }
    let outers: Vec<f32> = sectors.iter().map(|s| s.outer_r).collect();
    let mn = outers.iter().cloned().fold(f32::MAX, f32::min);
    let mx = outers.iter().cloned().fold(0.0, f32::max);
    // without fill, leaf depths differ
    assert!(mx - mn > 0.1, "expected uneven before fill, got {mn}..{mx}");
}
