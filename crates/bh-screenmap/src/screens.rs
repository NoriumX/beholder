use std::io::Cursor;
use std::path::{Path, PathBuf};

pub const THUMBNAIL_WIDTH: u32 = 360;

pub fn key(name: &str) -> String {
    name.trim().bytes().map(|b| format!("{b:02x}")).collect()
}

fn app_dir(dir: &Path, app: &str) -> PathBuf {
    dir.join(if app.trim().is_empty() {
        "_".to_string()
    } else {
        key(app)
    })
}

pub fn screen_file(dir: &Path, app: &str, name: &str) -> PathBuf {
    app_dir(dir, app).join(format!("{}.png", key(name)))
}

pub fn exported_dir(map_path: &Path) -> PathBuf {
    let file = map_path
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or_default();
    let base = file.strip_suffix(crate::SUFFIX).unwrap_or(file);
    map_path.with_file_name(format!("{base}.screens"))
}

pub fn thumbnail(png_bytes: &[u8], max_width: u32) -> Result<Vec<u8>, String> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
    let channels = info.color_type.samples();
    let (width, height) = (info.width as usize, info.height as usize);
    let factor = (info.width.div_ceil(max_width.max(1))).max(1) as usize;
    let (out_w, out_h) = (width.div_ceil(factor), height.div_ceil(factor));
    let mut out = Vec::with_capacity(out_w * out_h * channels);
    for oy in 0..out_h {
        for ox in 0..out_w {
            let mut sums = [0u32; 4];
            let mut count = 0u32;
            for y in oy * factor..((oy + 1) * factor).min(height) {
                for x in ox * factor..((ox + 1) * factor).min(width) {
                    let at = (y * width + x) * channels;
                    for c in 0..channels {
                        sums[c] += pixels[at + c] as u32;
                    }
                    count += 1;
                }
            }
            out.extend(sums[..channels].iter().map(|s| (s / count) as u8));
        }
    }
    let mut encoded = Vec::new();
    let mut encoder = png::Encoder::new(&mut encoded, out_w as u32, out_h as u32);
    encoder.set_color(info.color_type);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&out))
        .map_err(|e| e.to_string())?;
    Ok(encoded)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("png.{}.tmp", std::process::id()));
    std::fs::write(&temporary, bytes)
        .and_then(|()| std::fs::rename(&temporary, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
}

pub fn store(dir: &Path, app: &str, name: &str, png_bytes: &[u8]) -> Result<PathBuf, String> {
    let small = thumbnail(png_bytes, THUMBNAIL_WIDTH)?;
    let path = screen_file(dir, app, name);
    write_atomic(&path, &small).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

pub fn read(dir: &Path, app: &str, name: &str) -> Option<Vec<u8>> {
    std::fs::read(screen_file(dir, app, name)).ok()
}

pub fn export<'a>(
    dir: &Path,
    app: &str,
    names: impl IntoIterator<Item = &'a str>,
    map_path: &Path,
) -> std::io::Result<usize> {
    let target = exported_dir(map_path);
    let mut copied = 0;
    for name in names {
        let Some(bytes) = read(dir, app, name) else {
            continue;
        };
        write_atomic(&target.join(format!("{}.png", key(name))), &bytes)?;
        copied += 1;
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-screens-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn png_of(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = (0..width * height).flat_map(|_| rgba).collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&data)
            .unwrap();
        out
    }

    fn size_of(png_bytes: &[u8]) -> (u32, u32) {
        let info = png::Decoder::new(Cursor::new(png_bytes))
            .read_info()
            .unwrap();
        (info.info().width, info.info().height)
    }

    #[test]
    fn key_is_the_hex_of_the_trimmed_name() {
        assert_eq!(key("MY_ROUTE "), "4d595f524f555445");
        assert_eq!(key("Pago"), "5061676f");
    }

    #[test]
    fn thumbnail_shrinks_wide_screens_and_keeps_colors() {
        let small = thumbnail(&png_of(1080, 2400, [10, 200, 30, 255]), 360).unwrap();
        assert_eq!(size_of(&small), (360, 800));
        let mut reader = png::Decoder::new(Cursor::new(&small)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size()];
        reader.next_frame(&mut pixels).unwrap();
        assert_eq!(&pixels[..4], &[10, 200, 30, 255]);
    }

    #[test]
    fn thumbnail_keeps_narrow_screens_as_they_are() {
        assert_eq!(
            size_of(&thumbnail(&png_of(200, 400, [0, 0, 0, 255]), 360).unwrap()),
            (200, 400)
        );
    }

    #[test]
    fn thumbnail_rejects_bytes_that_are_not_png() {
        assert!(thumbnail(b"error: no devices", 360).is_err());
    }

    #[test]
    fn store_keeps_the_latest_screenshot_per_app_and_screen() {
        let dir = scratch("store");
        store(
            &dir,
            "com.example.shop",
            "HOME",
            &png_of(720, 1600, [1, 1, 1, 255]),
        )
        .unwrap();
        store(
            &dir,
            "com.example.shop",
            "HOME",
            &png_of(720, 1600, [2, 2, 2, 255]),
        )
        .unwrap();
        store(
            &dir,
            "com.other",
            "HOME",
            &png_of(720, 1600, [3, 3, 3, 255]),
        )
        .unwrap();
        let saved = read(&dir, "com.example.shop", "HOME").unwrap();
        assert_eq!(size_of(&saved), (360, 800));
        assert_ne!(saved, read(&dir, "com.other", "HOME").unwrap());
        assert!(read(&dir, "com.example.shop", "CART").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_copies_the_screens_next_to_the_map() {
        let dir = scratch("export");
        store(&dir, "app", "HOME", &png_of(10, 20, [9, 9, 9, 255])).unwrap();
        let map_path = dir.join("out").join("shop.screenmap.json");
        assert_eq!(export(&dir, "app", ["HOME", "CART"], &map_path).unwrap(), 1);
        let copied = dir
            .join("out")
            .join("shop.screens")
            .join(format!("{}.png", key("HOME")));
        assert_eq!(
            std::fs::read(copied).unwrap(),
            read(&dir, "app", "HOME").unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
#[cfg(test)]
mod audit_tests {
    use super::*;

    #[test]
    fn compares_only_matching_grids_and_distinguishes_contrast() {
        assert!(contrast([0, 0, 0], [255, 255, 255]) > 20.0);
        assert!(contrast([90, 90, 90], [120, 120, 120]) < 4.5);
        assert_eq!(
            pixel_change(&[10, 10, 10, 90, 90, 90], &[12, 12, 12, 0, 0, 0]),
            Some(50.0)
        );
        assert_eq!(pixel_change(&[], &[]), None);
        assert_eq!(pixel_change(&[0, 0, 0], &[0, 0]), None);
        assert!(audit_frame(&[0; 8], &[]).is_err());
    }
}
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luma = |color: [u8; 3]| {
        let [r, g, b] = color.map(|part| {
            let c = f64::from(part) / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (x, y) = (luma(a), luma(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn pixel_change(base: &[u8], current: &[u8]) -> Option<f64> {
    if base.is_empty() || base.len() != current.len() || base.len() % 3 != 0 {
        return None;
    }
    let changed = base
        .chunks_exact(3)
        .zip(current.chunks_exact(3))
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 18))
        .count();
    Some((changed as f64 * 30000.0 / base.len() as f64).round() / 100.0)
}

pub fn audit_frame(bytes: &[u8], labels: &[[i32; 4]]) -> Result<(Vec<u8>, usize), String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    if reader.output_buffer_size() > 48 * 1024 * 1024 {
        return Err("Screen exceeds 48 MiB".into());
    }
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
    let channels = info.color_type.samples();
    let (w, h) = (info.width as usize, info.height as usize);
    if channels < 3 || w < 64 || h < 100 {
        return Err("Expected an Android RGB screen".into());
    }
    let color = |x: usize, y: usize| -> [u8; 3] {
        let at = (y * w + x) * channels;
        [pixels[at], pixels[at + 1], pixels[at + 2]]
    };
    let mut low = 0;
    for bounds in labels.iter().take(128) {
        let [l, t, r, b] = bounds.map(|n| n.max(0) as usize);
        if l >= r || t >= b || r > w || b > h {
            continue;
        }
        let mut darkest = [255; 3];
        let mut lightest = [0; 3];
        let brightness = |c: [u8; 3]| c.iter().map(|n| u32::from(*n)).sum::<u32>();
        let stride = ((r - l) * (b - t) / 20000).max(1);
        for y in (t..b).step_by(stride) {
            for x in (l..r).step_by(2) {
                let p = color(x, y);
                if brightness(p) < brightness(darkest) {
                    darkest = p;
                }
                if brightness(p) > brightness(lightest) {
                    lightest = p;
                }
            }
        }
        if contrast(darkest, lightest) < 4.5 {
            low += 1;
        }
    }
    let mut grid = Vec::with_capacity(64 * 96 * 3);
    for y in 0..96 {
        for x in 0..64 {
            let mut sum = [0u32; 3];
            let mut count = 0;
            for row in (h * (y + 2) / 100)..(h * (y + 3) / 100) {
                for col in (w * x / 64)..(w * (x + 1) / 64) {
                    for (n, v) in color(col, row).iter().enumerate() {
                        sum[n] += u32::from(*v);
                    }
                    count += 1;
                }
            }
            grid.extend(sum.map(|s| (s / count) as u8));
        }
    }
    Ok((grid, low))
}
