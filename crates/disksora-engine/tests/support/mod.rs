/// Real, non-uniform images exercise the hash and comparison stages without external fixtures.
pub fn image_samples() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..12 {
        let image = image::RgbImage::from_fn(128, 128, |x, y| {
            image::Rgb([x as u8, (y + i) as u8, (x * y + i) as u8])
        });
        image.save(tmp.path().join(format!("a{i}.png"))).unwrap();
    }
    tmp
}
