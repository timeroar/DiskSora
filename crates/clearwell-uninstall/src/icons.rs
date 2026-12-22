//! Local program icons. See NOTICE for the RID-Uninstaller attribution.

use crate::inventory::App;
#[cfg(any(windows, test))]
use std::path::Path;

pub const SIZE: u32 = 48;

const GENERIC: &str = r"%SystemRoot%\System32\shell32.dll,2";
const INSTALLER: &str = r"%SystemRoot%\System32\MsiExec.exe";

fn sources(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.contains('|'))
        .chain([GENERIC])
        .collect::<Vec<_>>()
        .join("|")
}

pub fn app_sources(app: &App) -> String {
    if app.source == crate::inventory::Source::Store {
        let logo = store_logo(&app.icon, &app.install_location).unwrap_or_default();
        return sources(&[&logo, &app.install_location]);
    }
    // Without DisplayIcon, inventory may have recorded the uninstaller instead.
    if !app.is_msi && crate::cmdline::exe_of(&app.uninstall_string) == Some(&app.icon) {
        return sources(&[&app.install_location, &app.icon]);
    }
    sources(&[
        &app.icon,
        &app.install_location,
        if app.is_msi { INSTALLER } else { "" },
    ])
}

/// Update rows supply their own package-manager badge when local artwork is missing.
pub fn update_sources(app: &App) -> String {
    let sources = app_sources(app);
    sources
        .strip_suffix(GENERIC)
        .unwrap_or(&sources)
        .trim_end_matches('|')
        .to_owned()
}

// Package.Logo is a URI. Decode only local files and package-relative assets.
fn store_logo(uri: &str, dir: &str) -> Option<String> {
    let decode = |s: &str| {
        percent_encoding::percent_decode_str(s)
            .decode_utf8()
            .ok()
            .map(|path| path.replace('/', "\\"))
    };
    if let Some(path) = uri.strip_prefix("file:///") {
        decode(path)
    } else if let Some(path) = uri.strip_prefix("ms-appx:///") {
        Some(format!(
            r"{}\{}",
            dir.trim_end_matches(['\\', '/']),
            decode(path)?
        ))
    } else if !uri.contains("://") {
        Some(uri.to_owned())
    } else {
        None
    }
}

pub fn startup_sources(exe: &str) -> String {
    sources(&[exe])
}

// Store startup tasks have a package family and task name, but no executable.
pub fn store_task_sources(name: &str) -> String {
    match name.split_once('\\') {
        Some((family, _)) if !family.is_empty() => sources(&[&format!("APPX:{family}")]),
        _ => GENERIC.into(),
    }
}

#[cfg(any(windows, test))]
fn resource(source: &str) -> (&str, i32) {
    let (path, index) = source
        .rsplit_once(',')
        .and_then(|(p, i)| Some((p, i.trim().parse().ok()?)))
        .unwrap_or((source, 0));
    (path.trim().trim_matches('"'), index)
}

#[cfg(not(windows))]
pub fn rgba(_sources: &str) -> Option<Vec<u8>> {
    None
}

#[cfg(windows)]
pub use win::rgba;

#[cfg(any(windows, test))]
fn decode_png(path: &Path) -> Option<Vec<u8>> {
    use image::{ImageFormat, ImageReader, RgbaImage, imageops};
    let mut reader = ImageReader::open(path).ok()?;
    reader.set_format(ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let logo = reader
        .decode()
        .ok()?
        .resize(SIZE, SIZE, imageops::FilterType::Triangle)
        .into_rgba8();
    let mut square = RgbaImage::new(SIZE, SIZE);
    imageops::replace(
        &mut square,
        &logo,
        ((SIZE - logo.width()) / 2).into(),
        ((SIZE - logo.height()) / 2).into(),
    );
    Some(square.into_raw())
}

// AppX packages can ship only scale/targetsize variants. Try the most detailed first.
#[cfg(any(windows, test))]
fn read_logo(path: &Path) -> Option<Vec<u8>> {
    if let Some(pixels) = decode_png(path) {
        return Some(pixels);
    }
    let stem = format!("{}.", path.file_stem()?.to_string_lossy().to_lowercase());
    let mut variants: Vec<_> = std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            let suffix = name.strip_prefix(&stem)?;
            if !suffix.ends_with(".png")
                || suffix.contains("contrast")
                || !(suffix.starts_with("scale-") || suffix.starts_with("targetsize-"))
            {
                return None;
            }
            Some((e.metadata().ok()?.len(), e.path()))
        })
        .collect();
    variants.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    variants.into_iter().find_map(|(_, path)| decode_png(&path))
}

#[cfg(windows)]
mod win {
    use super::{read_logo, resource, store_logo};
    use std::path::{Path, PathBuf};
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::PCWSTR;

    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
        ReleaseDC,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
    };

    const SIZE: i32 = super::SIZE as i32;

    /// Read local resources only. Registry data may name UNC paths or mapped drives.
    fn local_path(path: &str) -> Option<PathBuf> {
        let path = PathBuf::from(crate::startup::expand_env(path));
        let normalized = crate::safety::norm(&path)?;
        if normalized.len() <= 2 {
            return None;
        }
        let root = [
            normalized.as_bytes()[0] as u16,
            b':' as u16,
            b'\\' as u16,
            0,
        ];
        // SAFETY: root contains a drive letter, colon, slash and terminating NUL.
        let kind = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
        // Removable, fixed, optical and RAM drives.
        matches!(kind, 2 | 3 | 5 | 6).then_some(path)
    }

    fn store_task_logo(family: &str) -> Option<Vec<u8>> {
        use windows::{Management::Deployment::PackageManager, core::HSTRING};
        let packages = PackageManager::new()
            .ok()?
            .FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))
            .ok()?;
        for pkg in packages {
            if pkg.IsResourcePackage().unwrap_or(true) {
                continue;
            }
            let dir = pkg
                .InstalledPath()
                .map(|p| p.to_string())
                .unwrap_or_default();
            if let Ok(uri) = pkg.Logo().and_then(|logo| logo.RawUri())
                && let Some(path) = store_logo(&uri.to_string(), &dir)
                && let Some(path) = local_path(&path)
                && let Some(pixels) = read_logo(&path)
            {
                return Some(pixels);
            }
            if let Some(dir) = local_path(&dir)
                && let Some(pixels) = program_icon(&dir)
            {
                return Some(pixels);
            }
        }
        None
    }

    /// Return straight RGBA pixels at SIZE × SIZE. The desktop client can use them without a PNG round trip.
    pub fn rgba(sources: &str) -> Option<Vec<u8>> {
        for source in sources.split('|') {
            if let Some(family) = source.strip_prefix("APPX:") {
                if let Some(pixels) = store_task_logo(family) {
                    return Some(pixels);
                }
                continue;
            }
            let (path, index) = resource(source);
            let Some(path) = local_path(path) else {
                continue;
            };
            if has_extension(&path, "png") {
                if let Some(pixels) = read_logo(&path) {
                    return Some(pixels);
                }
            } else if path.is_dir() {
                if let Some(pixels) = program_icon(&path) {
                    return Some(pixels);
                }
            } else if let Some(pixels) = extract_rgba(&path.to_string_lossy(), index) {
                return Some(pixels);
            }
            // Updates can move the named executable, or remove a package's Assets directory.
            if !path.exists() {
                for dir in path
                    .ancestors()
                    .skip(1)
                    .take(3)
                    .filter(|d| d.parent().is_some())
                {
                    if let Some(pixels) = program_icon(dir) {
                        return Some(pixels);
                    }
                }
            }
        }
        None
    }

    fn program_icon(dir: &Path) -> Option<Vec<u8>> {
        main_programs(dir)
            .into_iter()
            .find_map(|file| extract_rgba(&file.to_string_lossy(), 0))
    }

    fn has_extension(path: &Path, extension: &str) -> bool {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    }

    /// The programs in `dir`, largest first, without the installer's own helpers:
    /// the best guess at what the program's icon is when nothing names one.
    fn main_programs(dir: &Path) -> Vec<PathBuf> {
        // Entries that claim the Windows folder as their own would pick up some system tool's icon.
        let windows = std::env::var("SystemRoot")
            .unwrap_or_default()
            .to_lowercase();
        if windows.is_empty() || dir.to_string_lossy().to_lowercase().starts_with(&windows) {
            return Vec::new();
        }
        // Toolchains and IDEs keep theirs in `bin`, next to nothing but the uninstaller.
        Some(programs_in(dir))
            .filter(|found| !found.is_empty())
            .unwrap_or_else(|| programs_in(&dir.join("bin")))
    }

    fn programs_in(dir: &Path) -> Vec<PathBuf> {
        let mut programs: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| has_extension(&e.path(), "exe"))
            .filter(|e| {
                let name = e.file_name().to_string_lossy().to_lowercase();
                !["unins", "setup", "update", "crash", "helper"]
                    .iter()
                    .any(|helper| name.contains(helper))
            })
            .filter_map(|e| Some((e.metadata().ok()?.len(), e.path())))
            .collect();
        programs.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
        programs.into_iter().take(4).map(|(_, path)| path).collect()
    }

    fn extract_rgba(path: &str, index: i32) -> Option<Vec<u8>> {
        let mut file = [0u16; 260];
        let wide: Vec<u16> = path.encode_utf16().collect();
        if wide.len() >= file.len() {
            return None;
        }
        file[..wide.len()].copy_from_slice(&wide);

        let mut icons = [HICON::default()];
        // SAFETY: `file` is NUL-terminated and `icons` has room for the one icon requested.
        let got =
            unsafe { PrivateExtractIconsW(&file, index, SIZE, SIZE, Some(&mut icons), None, 0) };
        if got == 0 || got == u32::MAX || icons[0].is_invalid() {
            return None;
        }
        let icon = icons[0];

        let mut info = ICONINFO::default();
        let mut bgra = vec![0u8; (SIZE * SIZE * 4) as usize];
        let mut mask = bgra.clone();
        // SAFETY: handles come from the calls above and are released before returning;
        // both buffers are exactly SIZE x SIZE 32-bit pixels as described by `bmi`.
        let ok = unsafe {
            let ok = GetIconInfo(icon, &mut info).is_ok() && !info.hbmColor.is_invalid() && {
                let dc = GetDC(None);
                let read = |bitmap, pixels: &mut [u8]| {
                    let mut bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: SIZE,
                            biHeight: -SIZE, // top-down
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    GetDIBits(
                        dc,
                        bitmap,
                        0,
                        SIZE as u32,
                        Some(pixels.as_mut_ptr().cast()),
                        &mut bmi,
                        DIB_RGB_COLORS,
                    ) == SIZE
                };
                // Without a readable mask, treat every pixel as opaque (all-black mask).
                let ok = read(info.hbmColor, &mut bgra);
                if info.hbmMask.is_invalid() || !read(info.hbmMask, &mut mask) {
                    mask.fill(0);
                }
                ReleaseDC(None, dc);
                ok
            };
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
            let _ = DestroyIcon(icon);
            ok
        };
        if !ok {
            return None;
        }

        // Old-style icons carry no alpha channel (it reads as all zero); their shape is in the
        // mask bitmap instead, white where the icon is transparent. Icons with real alpha are
        // left exactly as they are.
        let no_alpha = bgra.chunks_exact(4).all(|p| p[3] == 0);
        for (p, m) in bgra.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
            p.swap(0, 2);
            if no_alpha {
                p[3] = if m[0] != 0 { 0 } else { 255 };
            }
        }
        Some(bgra)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A 16x16 icon in the pre-XP format: 24-bit colour, no alpha, shape given by the mask.
        /// All pixels are red; the mask makes the left half transparent.
        fn old_style_ico() -> Vec<u8> {
            let mut image = Vec::new();
            image.extend(40u32.to_le_bytes()); // BITMAPINFOHEADER
            image.extend(16i32.to_le_bytes());
            image.extend(32i32.to_le_bytes()); // colour rows + mask rows
            image.extend(1u16.to_le_bytes());
            image.extend(24u16.to_le_bytes());
            image.extend([0u8; 24]);
            image.extend([0u8, 0, 255].repeat(16 * 16)); // BGR
            image.extend([0xFFu8, 0x00, 0, 0].repeat(16)); // mask: 1 = transparent
            let mut ico = vec![0, 0, 1, 0, 1, 0, 16, 16, 0, 0, 1, 0, 24, 0];
            ico.extend((image.len() as u32).to_le_bytes());
            ico.extend(22u32.to_le_bytes());
            ico.extend(image);
            ico
        }

        #[test]
        fn icons_without_alpha_take_their_shape_from_the_mask() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("old.ico");
            std::fs::write(&path, old_style_ico()).unwrap();
            let rgba = extract_rgba(&path.to_string_lossy(), 0);
            std::fs::remove_file(&path).unwrap();
            let rgba = rgba.expect("the icon loads");
            let pixel = |x: usize, y: usize| &rgba[(y * SIZE as usize + x) * 4..][..4];
            assert_eq!(
                pixel(4, 24)[3],
                0,
                "masked-out half is transparent, not a black square"
            );
            assert_eq!(
                pixel(44, 24),
                [255, 0, 0, 255],
                "visible half keeps its colour"
            );
        }

        #[test]
        fn missing_files_and_install_folders_fall_back_to_a_real_program_or_windows() {
            use crate::icons::{GENERIC, startup_sources};
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            std::fs::create_dir(&bin).unwrap();
            let generic = rgba(GENERIC).expect("shell32.dll icon");
            let sources = startup_sources(&dir.path().to_string_lossy());
            std::fs::write(bin.join("tool.exe"), b"no resources").unwrap();
            assert_eq!(rgba(&sources), Some(generic.clone()));
            let real = format!(r"{}\regedit.exe", std::env::var("SystemRoot").unwrap());
            let own = rgba(&real).expect("regedit icon");
            assert_ne!(own, generic);
            std::fs::copy(&real, dir.path().join("Uninstall.exe")).unwrap();
            assert_eq!(rgba(&sources), Some(generic));
            std::fs::copy(&real, bin.join("studio.exe")).unwrap();
            assert_eq!(rgba(&sources), Some(own.clone()));
            assert_eq!(rgba(&bin.join("gone.exe").to_string_lossy()), Some(own));
            assert!(local_path(r"\\example\share\file.exe").is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_index_only_consumes_a_final_integer() {
        assert_eq!(
            resource(r#""C:\Program, Files\a.dll" , -21"#),
            (r"C:\Program, Files\a.dll", -21)
        );
        assert_eq!(
            resource(r#""C:\Program, Files\a.exe""#),
            (r"C:\Program, Files\a.exe", 0)
        );
        assert_eq!(resource(r"C:\old.exe,0"), (r"C:\old.exe", 0));
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_does_not_extract_icons() {
        assert!(rgba(&startup_sources("test.exe")).is_none());
    }

    #[test]
    fn store_png_preserves_transparency_and_skips_corrupt_and_contrast_variants() {
        let dir = tempfile::tempdir().unwrap();
        let logo = dir.path().join("Logo.png");
        std::fs::write(&logo, b"broken").unwrap();
        let pixel = image::Rgba([3u8, 12, 64, 120]);
        let image = image::RgbaImage::from_pixel(48, 48, pixel);
        image
            .save(dir.path().join("Logo.contrast-white.png"))
            .unwrap();
        assert!(read_logo(&logo).is_none());
        for name in [
            "Logo.targetsize-48_altform-unplated.png",
            "Logo.scale-100.png",
        ] {
            let variant = dir.path().join(name);
            image.save(&variant).unwrap();
            let rgba = read_logo(&logo).unwrap();
            assert_eq!(rgba.len(), 48 * 48 * 4);
            assert_eq!(rgba[..4], pixel.0);
            std::fs::remove_file(variant).unwrap();
        }
    }

    #[test]
    fn store_startup_tasks_share_the_family_logo_without_an_executable() {
        assert_eq!(
            store_task_sources(r"Publisher.Photo_xyz\LoginTask"),
            r"APPX:Publisher.Photo_xyz|%SystemRoot%\System32\shell32.dll,2"
        );
        assert_eq!(store_task_sources(""), GENERIC);
    }

    #[test]
    fn store_logo_uris_resolve_locally_before_the_package_directory() {
        let mut app = App {
            source: crate::inventory::Source::Store,
            icon: "file:///C:/My%20App/Assets/Logo.png".into(),
            install_location: r"C:\My App".into(),
            ..Default::default()
        };
        let expected = r"C:\My App\Assets\Logo.png|C:\My App|%SystemRoot%\System32\shell32.dll,2";
        assert_eq!(app_sources(&app), expected);
        app.icon = "ms-appx:///Assets/Logo.png".into();
        assert_eq!(app_sources(&app), expected);
        app.icon = "file://server/share/logo.png".into();
        assert_eq!(
            app_sources(&app),
            r"C:\My App|%SystemRoot%\System32\shell32.dll,2"
        );
    }

    #[test]
    fn prefer_the_installed_program_to_the_uninstaller_in_inventory() {
        let app = App {
            icon: r"C:\Photo Tool\unins000.exe".into(),
            uninstall_string: r#""C:\Photo Tool\unins000.exe" /S"#.into(),
            install_location: r"C:\Photo Tool".into(),
            ..Default::default()
        };
        assert_eq!(
            app_sources(&app),
            r"C:\Photo Tool|C:\Photo Tool\unins000.exe|%SystemRoot%\System32\shell32.dll,2"
        );
    }

    #[test]
    fn program_sources_keep_resource_indices_and_end_with_windows_fallbacks() {
        let mut app = App {
            icon: r#""C:\Tools, Inc\app.dll",-12"#.into(),
            install_location: r"C:\Tools, Inc".into(),
            ..Default::default()
        };
        assert_eq!(
            app_sources(&app),
            r#""C:\Tools, Inc\app.dll",-12|C:\Tools, Inc|%SystemRoot%\System32\shell32.dll,2"#
        );
        app.is_msi = true;
        app.icon = r"C:\Windows\Installer\Product.ico".into();
        assert_eq!(
            app_sources(&app),
            r"C:\Windows\Installer\Product.ico|C:\Tools, Inc|%SystemRoot%\System32\MsiExec.exe|%SystemRoot%\System32\shell32.dll,2"
        );
        assert_eq!(
            app_sources(&App::default()),
            r"%SystemRoot%\System32\shell32.dll,2"
        );
        assert_eq!(
            startup_sources(r"C:\bin\run.exe"),
            r"C:\bin\run.exe|%SystemRoot%\System32\shell32.dll,2"
        );
    }
}
