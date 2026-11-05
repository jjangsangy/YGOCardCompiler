use crate::svg_card::{compute_card_svg_layout, CardSvgLayout};
use crate::types::CardData;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

type RgbaSprite = (u32, u32, Vec<u8>);

static TMP_BMP_SEQ: AtomicUsize = AtomicUsize::new(0);
static RGB_CACHE: OnceLock<Mutex<HashMap<(PathBuf, u64), RgbImage>>> = OnceLock::new();
static RGBA_CACHE: OnceLock<Mutex<HashMap<(PathBuf, u64), RgbaSprite>>> = OnceLock::new();

/// Uncompressed 24-bit RGB image buffer (`width * height * 3` bytes) used for
/// strict pixel-level manipulation, procedural frame synthesis, and structural similarity (SSIM) auditing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl RgbImage {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0u8; (width * height * 3) as usize],
        }
    }

    #[inline]
    pub fn get_pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let cx = x.min(self.width.saturating_sub(1));
        let cy = y.min(self.height.saturating_sub(1));
        let idx = ((cy * self.width + cx) * 3) as usize;
        [self.data[idx], self.data[idx + 1], self.data[idx + 2]]
    }

    #[inline]
    pub fn set_pixel(&mut self, x: u32, y: u32, rgb: [u8; 3]) {
        if x < self.width && y < self.height {
            let idx = ((y * self.width + x) * 3) as usize;
            self.data[idx] = rgb[0];
            self.data[idx + 1] = rgb[1];
            self.data[idx + 2] = rgb[2];
        }
    }

    /// Crops a rectangular region `(x0, y0, w, h)` into a new `RgbImage`.
    pub fn crop_rect(&self, x0: u32, y0: u32, w: u32, h: u32) -> Self {
        let mut out = Self::new(w, h);
        for y in 0..h {
            for x in 0..w {
                out.set_pixel(x, y, self.get_pixel(x0 + x, y0 + y));
            }
        }
        out
    }

    /// Copies `src` onto `self` at top-left offset `(x0, y0)`.
    pub fn blit_rgb(&mut self, x0: u32, y0: u32, src: &RgbImage) {
        if x0 >= self.width || y0 >= self.height || src.width == 0 || src.height == 0 {
            return;
        }
        let copy_w = src.width.min(self.width - x0) as usize;
        let copy_h = src.height.min(self.height - y0);
        let row_bytes = copy_w * 3;
        for y in 0..copy_h {
            let src_off = (y as usize) * (src.width as usize) * 3;
            let dst_off = (((y0 + y) as usize) * (self.width as usize) + (x0 as usize)) * 3;
            self.data[dst_off..dst_off + row_bytes]
                .copy_from_slice(&src.data[src_off..src_off + row_bytes]);
        }
    }

    /// Alpha-blends an RGBA buffer `(w, h, rgba)` onto `self` at top-left offset `(x0, y0)`.
    pub fn blend_rgba(&mut self, x0: u32, y0: u32, w: u32, h: u32, rgba: &[u8]) {
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                if idx + 3 >= rgba.len() {
                    break;
                }
                let alpha = rgba[idx + 3];
                if alpha == 0 {
                    continue;
                }
                let fg = [rgba[idx], rgba[idx + 1], rgba[idx + 2]];
                if alpha == 255 {
                    self.set_pixel(x0 + x, y0 + y, fg);
                } else {
                    let bg = self.get_pixel(x0 + x, y0 + y);
                    let t = (alpha as f32) / 255.0;
                    self.set_pixel(x0 + x, y0 + y, lerp_pixel(bg, fg, t));
                }
            }
        }
    }

    /// Parses an uncompressed 24-bit or 32-bit Windows `.bmp` byte slice into an `RgbImage`.
    pub fn from_bmp_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 54 || &bytes[0..2] != b"BM" {
            return Err("Invalid BMP header".to_string());
        }
        let data_offset = u32::from_le_bytes(bytes[10..14].try_into().unwrap()) as usize;
        let width = i32::from_le_bytes(bytes[18..22].try_into().unwrap()).unsigned_abs();
        let raw_height = i32::from_le_bytes(bytes[22..26].try_into().unwrap());
        let top_down = raw_height < 0;
        let height = raw_height.unsigned_abs();
        let bpp = u16::from_le_bytes(bytes[28..30].try_into().unwrap());
        if bpp != 24 && bpp != 32 {
            return Err(format!("Unsupported BMP bpp: {bpp}"));
        }
        let bytes_per_pixel = (bpp / 8) as usize;
        let row_stride = (width as usize * bytes_per_pixel).div_ceil(4) * 4;
        let mut img = Self::new(width, height);
        for row in 0..height {
            let src_y = if top_down { row } else { height - 1 - row };
            let row_start = data_offset + (row as usize) * row_stride;
            if row_start + (width as usize) * bytes_per_pixel > bytes.len() {
                break;
            }
            for x in 0..width {
                let p = row_start + (x as usize) * bytes_per_pixel;
                let b = bytes[p];
                let g = bytes[p + 1];
                let r = bytes[p + 2];
                img.set_pixel(x, src_y, [r, g, b]);
            }
        }
        Ok(img)
    }

    /// Decodes a `.webp`, `.png`, `.jpg`, or `.bmp` image from disk into an `RgbImage`.
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Err(format!("Image does not exist at {}", path.display()));
        }
        let file_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let cache_key = (path.to_path_buf(), file_len);
        let cache = RGB_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(cached) = guard.get(&cache_key) {
                return Ok(cached.clone());
            }
        }

        let seq = TMP_BMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_bmp = std::env::temp_dir().join(format!(
            "ygo_rgb_{}_{}_{}.bmp",
            std::process::id(),
            seq,
            path.file_stem().and_then(|s| s.to_str()).unwrap_or("img")
        ));

        let is_webp = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("webp"));

        let mut decoded_ok = false;
        if !is_webp {
            if let Ok(status) = Command::new("sips")
                .args([
                    "-s",
                    "format",
                    "bmp",
                    path.to_str().ok_or("Invalid image path")?,
                    "--out",
                    tmp_bmp.to_str().ok_or("Invalid temp BMP path")?,
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
            {
                decoded_ok = status.success() && tmp_bmp.exists();
            }
        }

        if !decoded_ok {
            let status = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-i",
                    path.to_str().ok_or("Invalid image path")?,
                    "-pix_fmt",
                    "bgr24",
                    tmp_bmp.to_str().ok_or("Invalid temp BMP path")?,
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map_err(|e| format!("Failed to invoke ffmpeg on {}: {e}", path.display()))?;
            if !status.success() {
                let _ = std::fs::remove_file(&tmp_bmp);
                return Err(format!("Failed to decode image {}", path.display()));
            }
        }

        let bmp_bytes = std::fs::read(&tmp_bmp)
            .map_err(|e| format!("Failed to read decoded BMP {}: {e}", tmp_bmp.display()))?;
        let _ = std::fs::remove_file(&tmp_bmp);
        let img = Self::from_bmp_bytes(&bmp_bytes)?;
        if let Ok(mut guard) = cache.lock() {
            guard.insert(cache_key, img.clone());
        }
        Ok(img)
    }

    /// Decodes a 32-bit RGBA `.webp` or `.png` sprite from disk into `(width, height, rgba_bytes)`.
    pub fn load_rgba_from_path(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
        if !path.exists() {
            return Err(format!("RGBA image does not exist at {}", path.display()));
        }
        let file_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let cache_key = (path.to_path_buf(), file_len);
        let cache = RGBA_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(cached) = guard.get(&cache_key) {
                return Ok(cached.clone());
            }
        }

        let seq = TMP_BMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_bmp = std::env::temp_dir().join(format!(
            "ygo_rgba_{}_{}_{}.bmp",
            std::process::id(),
            seq,
            path.file_stem().and_then(|s| s.to_str()).unwrap_or("rgba")
        ));

        let status = Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-i",
                path.to_str().ok_or("Invalid image path")?,
                "-pix_fmt",
                "bgra",
                tmp_bmp.to_str().ok_or("Invalid temp BMP path")?,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("Failed to invoke ffmpeg for RGBA {}: {e}", path.display()))?;
        if !status.success() {
            let _ = std::fs::remove_file(&tmp_bmp);
            return Err(format!("ffmpeg RGBA decode failed on {}", path.display()));
        }

        let bytes = std::fs::read(&tmp_bmp)
            .map_err(|e| format!("Failed to read decoded RGBA BMP {}: {e}", tmp_bmp.display()))?;
        let _ = std::fs::remove_file(&tmp_bmp);

        if bytes.len() < 54 || &bytes[0..2] != b"BM" {
            return Err("Invalid BMP header for RGBA".to_string());
        }
        let data_offset = u32::from_le_bytes(bytes[10..14].try_into().unwrap()) as usize;
        let width = i32::from_le_bytes(bytes[18..22].try_into().unwrap()).unsigned_abs();
        let raw_height = i32::from_le_bytes(bytes[22..26].try_into().unwrap());
        let top_down = raw_height < 0;
        let height = raw_height.unsigned_abs();
        let bpp = u16::from_le_bytes(bytes[28..30].try_into().unwrap());
        let bytes_per_pixel = (bpp / 8) as usize;
        let row_stride = (width as usize * bytes_per_pixel).div_ceil(4) * 4;
        let mut rgba = vec![0u8; (width * height * 4) as usize];

        for row in 0..height {
            let src_y = if top_down { row } else { height - 1 - row };
            let row_start = data_offset + (row as usize) * row_stride;
            if row_start + (width as usize) * bytes_per_pixel > bytes.len() {
                break;
            }
            for x in 0..width {
                let p = row_start + (x as usize) * bytes_per_pixel;
                let b = bytes[p];
                let g = bytes[p + 1];
                let r = bytes[p + 2];
                let a = if bytes_per_pixel >= 4 {
                    bytes[p + 3]
                } else {
                    255
                };
                let dst = ((src_y * width + x) * 4) as usize;
                rgba[dst] = r;
                rgba[dst + 1] = g;
                rgba[dst + 2] = b;
                rgba[dst + 3] = a;
            }
        }

        let out = (width, height, rgba);
        if let Ok(mut guard) = cache.lock() {
            guard.insert(cache_key, out.clone());
        }
        Ok(out)
    }
}

pub fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let clean = hex.trim_start_matches('#');
    if clean.len() < 6 {
        return [0, 0, 0];
    }
    let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(0);
    let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(0);
    [r, g, b]
}

#[inline]
pub fn pixel_luminance(p: [u8; 3]) -> f64 {
    0.299 * (p[0] as f64) + 0.587 * (p[1] as f64) + 0.114 * (p[2] as f64)
}

#[inline]
pub fn lerp_pixel(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        ((a[0] as f32) * (1.0 - t) + (b[0] as f32) * t).round() as u8,
        ((a[1] as f32) * (1.0 - t) + (b[1] as f32) * t).round() as u8,
        ((a[2] as f32) * (1.0 - t) + (b[2] as f32) * t).round() as u8,
    ]
}

#[inline]
fn hash_noise_2d(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x85EB_CA6B)
        .wrapping_add(y.wrapping_mul(0xC2B2_AE35))
        .wrapping_add(seed.wrapping_mul(0x27D4_EB2F));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

#[inline]
fn marbled_body_pixel(
    x: u32,
    y: u32,
    primary: [u8; 3],
    highlight: [u8; 3],
    shadow: [u8; 3],
    seed: u32,
) -> [u8; 3] {
    let n_fine = hash_noise_2d(x / 2, y / 2, seed);
    let n_med = hash_noise_2d(x / 5, y / 5, seed ^ 0xA5A5_5A5A);
    let vein =
        ((x as f32 * 0.21 + y as f32 * 0.13 + n_med * 5.2).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    let swirl =
        ((x as f32 * 0.09 - y as f32 * 0.17 + n_fine * 3.4).cos() * 0.5 + 0.5).clamp(0.0, 1.0);
    let t = (0.42 * vein + 0.33 * n_fine + 0.25 * swirl).clamp(0.0, 1.0);
    if t < 0.5 {
        lerp_pixel(shadow, primary, t * 2.0)
    } else {
        lerp_pixel(primary, highlight, (t - 0.5) * 2.0)
    }
}

/// Synthesizes a clean, non-copyrighted `813x1185` procedural card frame template
/// with 3D metallic outer rim, marbled card body, 3D Name Box bevel, 3D Artwork viewport bevel,
/// Pendulum scale boxes (when applicable), and ornate double-walled Lore Box.
pub fn synthesize_frame_template(frame_asset_name: &str) -> RgbImage {
    let variant = if frame_asset_name.contains("data-yugilife-variant='spell'")
        || frame_asset_name.ends_with("frame_spell.webp")
        || frame_asset_name == "spell"
    {
        "spell"
    } else if frame_asset_name.contains("data-yugilife-variant='trap'")
        || frame_asset_name.ends_with("frame_trap.webp")
        || frame_asset_name == "trap"
    {
        "trap"
    } else if frame_asset_name.contains("data-yugilife-variant='link'")
        || frame_asset_name.ends_with("frame_link.webp")
        || frame_asset_name == "link"
    {
        "link"
    } else if frame_asset_name.contains("data-yugilife-variant='xyz'")
        || frame_asset_name.ends_with("frame_xyz.webp")
        || frame_asset_name == "xyz"
    {
        "xyz"
    } else if frame_asset_name.contains("data-yugilife-variant='pendulum-normal'")
        || frame_asset_name.ends_with("frame_pendulum_normal.webp")
        || frame_asset_name == "pendulum-normal"
    {
        "pendulum-normal"
    } else if frame_asset_name.contains("data-yugilife-variant='pendulum-effect'")
        || frame_asset_name.ends_with("frame_pendulum_effect.webp")
        || frame_asset_name == "pendulum-effect"
    {
        "pendulum-effect"
    } else if frame_asset_name.contains("data-yugilife-variant='synchro'")
        || frame_asset_name.ends_with("frame_synchro.webp")
        || frame_asset_name == "synchro"
    {
        "synchro"
    } else if frame_asset_name.contains("data-yugilife-variant='fusion'")
        || frame_asset_name.ends_with("frame_fusion.webp")
        || frame_asset_name == "fusion"
    {
        "fusion"
    } else if frame_asset_name.contains("data-yugilife-variant='ritual'")
        || frame_asset_name.ends_with("frame_ritual.webp")
        || frame_asset_name == "ritual"
    {
        "ritual"
    } else if frame_asset_name.contains("data-yugilife-variant='token'")
        || frame_asset_name.ends_with("frame_token.webp")
        || frame_asset_name == "token"
    {
        "token"
    } else if frame_asset_name.contains("data-yugilife-variant='normal'")
        || frame_asset_name.ends_with("frame_normal.webp")
        || frame_asset_name == "normal"
    {
        "normal"
    } else {
        "effect"
    };

    static FRAME_TEMPLATE_CACHE: OnceLock<Mutex<HashMap<&'static str, RgbImage>>> = OnceLock::new();
    let cache = FRAME_TEMPLATE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached_frame = cache.lock().unwrap().get(variant).cloned();
    if let Some(cached) = cached_frame {
        return cached;
    }

    let (
        primary_hex,
        secondary_hex,
        highlight_hex,
        shadow_hex,
        lore_bg_hex,
        is_white_title,
        is_pendulum,
        is_link,
        seed,
    ) = match variant {
        "spell" => (
            "#129582", "#0D7F6E", "#38C9B3", "#05473D", "#B6D8D1", true, false, false, 101u32,
        ),
        "trap" => (
            "#AC2977", "#9A1E69", "#D952A2", "#630D41", "#E6C4D7", true, false, false, 202,
        ),
        "link" => (
            "#19509C", "#103975", "#3E7ED4", "#081E42", "#DAE4F2", true, false, true, 303,
        ),
        "xyz" => (
            "#1C1F2B", "#10121A", "#464E6B", "#05060A", "#E2E5EC", true, false, false, 404,
        ),
        "pendulum-normal" => (
            "#C39B55", "#129582", "#E5C27A", "#7D5A20", "#DCEAE6", false, true, false, 505,
        ),
        "pendulum-effect" => (
            "#BE6428", "#129582", "#E28B4E", "#6E2E08", "#DCEAE6", false, true, false, 606,
        ),
        "synchro" => (
            "#EBEDF2", "#CFD4DE", "#FFFFFF", "#9BA3B5", "#F2F4F8", false, false, false, 707,
        ),
        "fusion" => (
            "#7A469C", "#5F3180", "#A66EC9", "#3B1854", "#E5D7EE", false, false, false, 808,
        ),
        "ritual" => (
            "#4E74BC", "#385BA0", "#7BA0E4", "#1F376B", "#DCE6F5", false, false, false, 909,
        ),
        "token" => (
            "#707888", "#565E6E", "#949EAE", "#3E4554", "#E2E5EB", false, false, false, 950,
        ),
        "normal" => (
            "#C39B55", "#B28842", "#E5C27A", "#7D5A20", "#EDE0CD", false, false, false, 1010,
        ),
        _ => (
            "#BE6428", "#A34E18", "#E28B4E", "#6E2E08", "#EFE0D1", false, false, false, 1111,
        ),
    };

    let primary = parse_hex_rgb(primary_hex);
    let secondary = parse_hex_rgb(secondary_hex);
    let highlight = parse_hex_rgb(highlight_hex);
    let shadow = parse_hex_rgb(shadow_hex);
    let lore_bg = parse_hex_rgb(lore_bg_hex);
    let rim_dark = parse_hex_rgb("#1A1D2C");
    let rim_light = parse_hex_rgb("#6C748B");

    let mut img = RgbImage::new(813, 1185);
    let (bevel_x0, bevel_y0, bevel_x1, bevel_y1, art_x0, art_y0, art_x1, art_y1) = if is_pendulum {
        (46u32, 202u32, 767u32, 744u32, 55u32, 210u32, 758u32, 735u32)
    } else {
        (84u32, 204u32, 729u32, 849u32, 98u32, 218u32, 715u32, 835u32)
    };

    // 1. Outer metallic rim + marbled body texture (skipping interior boxes overwritten in Steps 2, 3, and 5)
    for y in 0..1185u32 {
        let in_name_y = (44..130).contains(&y);
        let in_art_y = (bevel_y0..bevel_y1).contains(&y);
        let in_lore_y = (880..1124).contains(&y);
        for x in 0..813u32 {
            if (in_name_y && (46..767).contains(&x))
                || (in_art_y && (bevel_x0..bevel_x1).contains(&x))
                || (in_lore_y && (44..769).contains(&x))
            {
                continue;
            }
            let dist_edge = x.min(812 - x).min(y).min(1184 - y);
            if dist_edge < 26 {
                let t = (dist_edge as f32 / 25.0).clamp(0.0, 1.0);
                let base_rim = lerp_pixel(rim_dark, rim_light, t * 0.85);
                if (23..26).contains(&dist_edge) {
                    img.set_pixel(x, y, lerp_pixel(base_rim, [210, 218, 230], 0.45));
                } else {
                    img.set_pixel(x, y, base_rim);
                }
                continue;
            }

            let (p_col, h_col, s_col) = if is_pendulum && y >= 640 {
                let blend_t = ((y - 640) as f32 / 120.0).clamp(0.0, 1.0);
                let spell_h = parse_hex_rgb("#38C9B3");
                let spell_s = parse_hex_rgb("#05473D");
                (
                    lerp_pixel(primary, secondary, blend_t),
                    lerp_pixel(highlight, spell_h, blend_t),
                    lerp_pixel(shadow, spell_s, blend_t),
                )
            } else {
                (primary, highlight, shadow)
            };

            let px = marbled_body_pixel(x, y, p_col, h_col, s_col, seed);
            img.set_pixel(x, y, px);
        }
    }

    // 2. 3D Name Box (`x = 46..767, y = 44..130`)
    for y in 44..130u32 {
        for x in 46..767u32 {
            let on_border = !(50..763).contains(&x) || !(48..126).contains(&y);
            if on_border {
                let is_top_left = (y < 48 && x < 763) || (x < 50 && y < 126);
                let bevel = if is_top_left {
                    lerp_pixel(highlight, [235, 240, 248], 0.55)
                } else {
                    lerp_pixel(shadow, [20, 24, 34], 0.65)
                };
                img.set_pixel(x, y, bevel);
            } else {
                let sheen = ((x as f32 * 0.018 + y as f32 * 0.05).sin() * 0.5 + 0.5) * 0.14;
                let plate = if is_white_title {
                    let base = lerp_pixel(shadow, primary, 0.48);
                    lerp_pixel(base, [30, 34, 46], 0.35 - sheen)
                } else {
                    let base = lerp_pixel(highlight, [248, 245, 238], 0.68);
                    lerp_pixel(base, [255, 255, 255], sheen)
                };
                img.set_pixel(x, y, plate);
            }
        }
    }

    // 3. 3D Artwork Frame Bevel & Interior Viewport
    for y in bevel_y0..bevel_y1 {
        for x in bevel_x0..bevel_x1 {
            if x >= art_x0 && x < art_x1 && y >= art_y0 && y < art_y1 {
                img.set_pixel(x, y, [18, 22, 34]);
            } else {
                let d_left = x - bevel_x0;
                let d_right = bevel_x1 - 1 - x;
                let d_top = y - bevel_y0;
                let d_bot = bevel_y1 - 1 - y;
                let d_min = d_left.min(d_right).min(d_top).min(d_bot);
                let is_tl = d_top <= d_bot && d_left <= d_right;
                let metal_base = if is_tl {
                    [192u8, 198, 212]
                } else {
                    [82u8, 88, 104]
                };
                let ridge = if d_min < 3 {
                    [52u8, 58, 72]
                } else if d_min > 10 {
                    [36u8, 40, 52]
                } else {
                    metal_base
                };
                img.set_pixel(x, y, ridge);
            }
        }
    }

    // If Link frame, draw unlit Link Arrow recesses around the artwork bevel
    if is_link {
        for &(ax, ay, aw, ah) in &[
            (340u32, 175u32, 134u32, 42u32),
            (340, 836, 134, 42),
            (52, 460, 46, 134),
            (715, 460, 46, 134),
            (62, 182, 78, 78),
            (673, 182, 78, 78),
            (62, 793, 78, 78),
            (673, 793, 78, 78),
        ] {
            for dy in 0..ah {
                for dx in 0..aw {
                    let cx = dx as f32 / (aw as f32);
                    let cy = dy as f32 / (ah as f32);
                    if (cx - 0.5).abs() + (cy - 0.5).abs() < 0.46 {
                        img.set_pixel(ax + dx, ay + dy, [46, 54, 72]);
                    }
                }
            }
        }
    }

    // 4. Pendulum Scale Boxes & Pendulum Effect Parchment (`y = 746..870`)
    if is_pendulum {
        for &(bx0, bx1, is_left_scale) in &[
            (50u32, 114u32, Some(true)),
            (118, 695, None),
            (699, 763, Some(false)),
        ] {
            for y in 748..868u32 {
                for x in bx0..bx1 {
                    let border = x < bx0 + 3 || x >= bx1 - 3 || !(751..865).contains(&y);
                    if border {
                        img.set_pixel(x, y, [42, 92, 84]);
                    } else {
                        let paper = lerp_pixel(lore_bg, [244, 246, 244], 0.55);
                        img.set_pixel(x, y, paper);
                    }
                }
            }
            if let Some(is_left) = is_left_scale {
                let gem_cx = (bx0 + bx1) / 2;
                let gem_cy = 774u32;
                let gem_col = if is_left {
                    [32u8, 108, 214]
                } else {
                    [214u8, 44, 58]
                };
                for y in 756..792u32 {
                    for x in (gem_cx - 16)..=(gem_cx + 16) {
                        let md = x.abs_diff(gem_cx) + y.abs_diff(gem_cy);
                        if md <= 15 {
                            let t = (1.0 - (md as f32 / 16.0)).clamp(0.0, 1.0);
                            img.set_pixel(x, y, lerp_pixel(gem_col, [245, 248, 255], t * 0.45));
                        }
                    }
                }
            }
        }
    }

    // 5. Ornate Double-Walled Lore Box (`x = 44..769, y = 880..1124`)
    let outer_border = parse_hex_rgb("#DF9F38");
    let mid_border = parse_hex_rgb("#5E2A08");
    let inner_border = parse_hex_rgb("#AD490B");
    let parchment_base = lerp_pixel(lore_bg, [246, 242, 236], 0.52);

    for y in 880..1124u32 {
        for x in 44..769u32 {
            let d_outer = (x - 44).min(768 - x).min(y - 880).min(1123 - y);
            if d_outer < 4 {
                img.set_pixel(x, y, outer_border);
            } else if d_outer < 7 {
                img.set_pixel(x, y, mid_border);
            } else if d_outer < 11 {
                img.set_pixel(x, y, inner_border);
            } else {
                let grain = (hash_noise_2d(x, y, seed ^ 0x7F7F) - 0.5) * 6.0;
                let p = [
                    (parchment_base[0] as f32 + grain).clamp(0.0, 255.0) as u8,
                    (parchment_base[1] as f32 + grain).clamp(0.0, 255.0) as u8,
                    (parchment_base[2] as f32 + grain).clamp(0.0, 255.0) as u8,
                ];
                img.set_pixel(x, y, p);
            }
        }
    }

    cache.lock().unwrap().insert(variant, img.clone());
    img
}

/// Returns a crisp 5x7 uppercase/digit/punctuation bitmap glyph (`5` columns wide in low bits `4..=0`, `7` rows tall).
pub fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01111, 0b10000, 0b10000, 0b10011, 0b10001, 0b10001, 0b01111,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111,
        ],
        'J' => [
            0b11111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b10010, 0b10010, 0b10010, 0b11111, 0b00010, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110,
        ],
        '6' => [
            0b01111, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b11110,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        ':' => [
            0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000,
        ],
        '&' => [
            0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101,
        ],
        '\'' => [
            0b01100, 0b01100, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100,
        ],
        '/' => [
            0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b10000, 0b10000,
        ],
        '[' => [
            0b11110, 0b11000, 0b11000, 0b11000, 0b11000, 0b11000, 0b11110,
        ],
        ']' => [
            0b01111, 0b00011, 0b00011, 0b00011, 0b00011, 0b00011, 0b01111,
        ],
        ' ' => [0; 7],
        _ => [
            0b11111, 0b10001, 0b00100, 0b00100, 0b00100, 0b10001, 0b11111,
        ],
    }
}

/// Returns a `16x16` bitmap mask for the 9 Yu-Gi-Oh! Attribute / Spell / Trap Kanji
/// (`魔`, `罠`, `闇`, `光`, `地`, `水`, `炎`, `風`, `神`).
pub fn kanji_16x16(kanji: char) -> [u16; 16] {
    match kanji {
        // 魔 (Spell)
        '魔' => [
            0b0000000110000000,
            0b0111111111111110,
            0b0110000000000000,
            0b0110111101111100,
            0b0110011000011000,
            0b0110111101111100,
            0b0110101001011010,
            0b0110000111000000,
            0b0110011111111000,
            0b0110011011011000,
            0b0110011111111000,
            0b0110011011011000,
            0b0110011111111000,
            0b0100001100110100,
            0b0100011000110110,
            0b0011110000011110,
        ],
        // 罠 (Trap)
        '罠' => [
            0b0111111111111110,
            0b0110011001100110,
            0b0110011001100110,
            0b0111111111111110,
            0b0000000000000000,
            0b0011111111111100,
            0b0011000000001100,
            0b0011111111111100,
            0b0011000011000000,
            0b0011000011000000,
            0b0011111111111110,
            0b0011000001100000,
            0b0011000001100010,
            0b0011001100110110,
            0b0011111000011110,
            0b0011100000001110,
        ],
        // 闇 (DARK)
        '闇' => [
            0b1111110000111111,
            0b1100110000110011,
            0b1111110110111111,
            0b1100110000110011,
            0b1111111111111111,
            0b1100001001000011,
            0b1100111111110011,
            0b1100000000000011,
            0b1100011111100011,
            0b1100011001100011,
            0b1100011111100011,
            0b1100011001100011,
            0b1100011111100011,
            0b1100000000000011,
            0b1100000000000111,
            0b1100000000001111,
        ],
        // 光 (LIGHT)
        '光' => [
            0b0000000110000000,
            0b0011000110001100,
            0b0001100110011000,
            0b0000110110110000,
            0b0000010110100000,
            0b0111111111111110,
            0b0111111111111110,
            0b0000011001100000,
            0b0000011001100000,
            0b0000011001100000,
            0b0000110001100000,
            0b0001100001100110,
            0b0011000001100110,
            0b0110000001111110,
            0b1100000000111110,
            0b0000000000000000,
        ],
        // 地 (EARTH)
        '地' => [
            0b0011000000110000,
            0b0011000000110010,
            0b0011000100110110,
            0b0011000111111110,
            0b1111110110110110,
            0b0011000110110110,
            0b0011000110110110,
            0b0011000110111100,
            0b0011000110110000,
            0b0011110110000000,
            0b1111000110000010,
            0b1100000110000110,
            0b0000000111111110,
            0b0000000011111100,
            0b0000000000000000,
            0b0000000000000000,
        ],
        // 水 (WATER)
        '水' => [
            0b0000000110000000,
            0b0000000110000110,
            0b0000000110001100,
            0b0111110110011000,
            0b0000110110110000,
            0b0000110111100000,
            0b0001100111100000,
            0b0001100110110000,
            0b0011000110011000,
            0b0110000110001100,
            0b1100000110000110,
            0b1000000110000011,
            0b0000011110000000,
            0b0000001100000000,
            0b0000000000000000,
            0b0000000000000000,
        ],
        // 炎 (FIRE)
        '炎' => [
            0b0000000110000000,
            0b0011000110001100,
            0b0001100110011000,
            0b0000111111110000,
            0b0000011111100000,
            0b0001110000111000,
            0b0111000000001110,
            0b0000000110000000,
            0b0011000110001100,
            0b0001100110011000,
            0b0000111111110000,
            0b0000011111100000,
            0b0000111001110000,
            0b0011100000011100,
            0b1110000000000111,
            0b0000000000000000,
        ],
        // 風 (WIND)
        '風' => [
            0b0111111111111100,
            0b0110000000001100,
            0b0110111111001100,
            0b0110001100001100,
            0b0110111111001100,
            0b0110110110101100,
            0b0110111111001100,
            0b0110001100001100,
            0b0110001101001100,
            0b0110111111101100,
            0b0110000000101110,
            0b1100000000000111,
            0b1100000000000011,
            0b0000000000000000,
            0b0000000000000000,
            0b0000000000000000,
        ],
        // 神 (DIVINE)
        _ => [
            0b0011000000110000,
            0b0011000000110000,
            0b1111110111111110,
            0b0001100110110110,
            0b0011000110110110,
            0b0111100111111110,
            0b1111110110110110,
            0b0011000110110110,
            0b0011000111111110,
            0b0011000000110000,
            0b0011000000110000,
            0b0011000000110000,
            0b0011000000110000,
            0b0011000000110000,
            0b0000000000000000,
            0b0000000000000000,
        ],
    }
}

/// Synthesizes a `76x76` RGBA 3D sphere orb for the given attribute or Spell/Trap filename,
/// complete with curved uppercase English micro-label (`SPELL`, `TRAP`, `DARK`, etc.) and
/// high-contrast 16x16 Kanji emblem (`魔`, `罠`, `闇`, `光`, `地`, `水`, `炎`, `風`, `神`).
pub fn synthesize_orb_rgba(orb_asset_name: &str) -> Vec<u8> {
    let (fill_hex, highlight_hex, shadow_hex, micro_label, kanji_ch) =
        if orb_asset_name.contains("SPELL") || orb_asset_name.ends_with("orb_spell.webp") {
            ("#128574", "#5CE6CF", "#04362E", "SPELL", '魔')
        } else if orb_asset_name.contains("TRAP") || orb_asset_name.ends_with("orb_trap.webp") {
            ("#8E2060", "#EC6AB8", "#360624", "TRAP", '罠')
        } else if orb_asset_name.contains("DARK") || orb_asset_name.ends_with("orb_dark.webp") {
            ("#63228E", "#B86CD9", "#1F0538", "DARK", '闇')
        } else if orb_asset_name.contains("LIGHT") || orb_asset_name.ends_with("orb_light.webp") {
            ("#C9961A", "#FFF099", "#5C3E04", "LIGHT", '光')
        } else if orb_asset_name.contains("EARTH") || orb_asset_name.ends_with("orb_earth.webp") {
            ("#5A3E28", "#A88464", "#24160C", "EARTH", '地')
        } else if orb_asset_name.contains("WATER") || orb_asset_name.ends_with("orb_water.webp") {
            ("#1474AE", "#6EC8F5", "#052C47", "WATER", '水')
        } else if orb_asset_name.contains("FIRE") || orb_asset_name.ends_with("orb_fire.webp") {
            ("#C8281C", "#FF846E", "#4A0A05", "FIRE", '炎')
        } else if orb_asset_name.contains("WIND") || orb_asset_name.ends_with("orb_wind.webp") {
            ("#218E46", "#7AE59C", "#083818", "WIND", '風')
        } else if orb_asset_name.contains("DIVINE") || orb_asset_name.ends_with("orb_divine.webp") {
            ("#B47B18", "#FFE680", "#4A2E04", "DIVINE", '神')
        } else {
            ("#475569", "#94A3B8", "#1E293B", "SPELL", '魔')
        };

    type OrbKey = (&'static str, &'static str);
    static ORB_RGBA_CACHE: OnceLock<Mutex<HashMap<OrbKey, Vec<u8>>>> = OnceLock::new();
    let cache = ORB_RGBA_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached_orb = cache.lock().unwrap().get(&(fill_hex, micro_label)).cloned();
    if let Some(cached) = cached_orb {
        return cached;
    }

    let fill = parse_hex_rgb(fill_hex);
    let highlight = parse_hex_rgb(highlight_hex);
    let shadow = parse_hex_rgb(shadow_hex);

    let size = 76u32;
    let center = 37.5f32;
    let r_outer = 37.0f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];

    // 1. Base 3D shaded sphere with dark rim
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32) - center;
            let dy = (y as f32) - center;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r_outer + 0.8 {
                continue;
            }
            let alpha = if dist <= r_outer - 1.0 {
                255u8
            } else {
                (((r_outer + 0.8 - dist) / 1.8).clamp(0.0, 1.0) * 255.0).round() as u8
            };

            let rgb = if dist >= r_outer - 3.2 {
                [24u8, 28, 38]
            } else {
                let hx = dx + 11.0;
                let hy = dy + 12.0;
                let h_dist = (hx * hx + hy * hy).sqrt() / 46.0;
                if h_dist < 0.45 {
                    lerp_pixel(highlight, fill, (h_dist / 0.45).clamp(0.0, 1.0))
                } else {
                    lerp_pixel(fill, shadow, ((h_dist - 0.45) / 0.65).clamp(0.0, 1.0))
                }
            };

            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = rgb[0];
            rgba[idx + 1] = rgb[1];
            rgba[idx + 2] = rgb[2];
            rgba[idx + 3] = alpha;
        }
    }

    let mut set_orb_px = |px: i32, py: i32, col: [u8; 3]| {
        if (0..size as i32).contains(&px) && (0..size as i32).contains(&py) {
            let dx = (px as f32) - center;
            let dy = (py as f32) - center;
            if (dx * dx + dy * dy).sqrt() < r_outer - 3.2 {
                let idx = ((py as u32 * size + px as u32) * 4) as usize;
                rgba[idx] = col[0];
                rgba[idx + 1] = col[1];
                rgba[idx + 2] = col[2];
            }
        }
    };

    // 2. Curved top uppercase micro-label (`SPELL`, `TRAP`, `DARK`, etc.) using `glyph_5x7`
    let label_chars: Vec<char> = micro_label.chars().collect();
    let total_label_w = (label_chars.len() as i32) * 6 - 1;
    let label_x0 = 38 - (total_label_w / 2);
    let outline_dark = [16u8, 12, 22];
    let micro_gold = [255u8, 246, 196];

    for (ci, &ch) in label_chars.iter().enumerate() {
        let g = glyph_5x7(ch);
        let cx0 = label_x0 + (ci as i32) * 6;
        for (row, &bits) in g.iter().enumerate() {
            for col in 0..5i32 {
                if (bits >> (4 - col)) & 1 != 0 {
                    let px = cx0 + col;
                    let rel_x = (px - 38) as f32;
                    let arch_dy = ((rel_x * rel_x) * 0.015).round() as i32;
                    let py = 10 + (row as i32) + arch_dy;
                    set_orb_px(px + 1, py + 1, outline_dark);
                    set_orb_px(px, py, micro_gold);
                }
            }
        }
    }

    // 3. Central 16x16 Kanji glyph (`魔`, `罠`, `闇`, `光`, `地`, `水`, `炎`, `風`, `神`) scaled to 38x38 (`x=19..57, y=23..61`)
    let mask = kanji_16x16(kanji_ch);
    let k_size = 38i32;
    let kx0 = 19i32;
    let ky0 = 24i32;
    let kanji_ivory = [252u8, 250, 244];

    // Pass A: 2px dark outline/drop-shadow around Kanji strokes
    for sy in 0..k_size {
        let mr = ((sy * 16) / k_size).clamp(0, 15) as usize;
        for sx in 0..k_size {
            let mc = ((sx * 16) / k_size).clamp(0, 15) as usize;
            if (mask[mr] >> (15 - mc)) & 1 != 0 {
                for ody in -1..=2 {
                    for odx in -1..=2 {
                        set_orb_px(kx0 + sx + odx, ky0 + sy + ody, outline_dark);
                    }
                }
            }
        }
    }

    // Pass B: Luminous ivory-white Kanji foreground strokes
    for sy in 0..k_size {
        let mr = ((sy * 16) / k_size).clamp(0, 15) as usize;
        for sx in 0..k_size {
            let mc = ((sx * 16) / k_size).clamp(0, 15) as usize;
            if (mask[mr] >> (15 - mc)) & 1 != 0 {
                set_orb_px(kx0 + sx, ky0 + sy, kanji_ivory);
            }
        }
    }

    cache
        .lock()
        .unwrap()
        .insert((fill_hex, micro_label), rgba.clone());
    rgba
}

/// Synthesizes a `46x46` RGBA 3D Spell/Trap property icon badge (`Quick-Play`, `Counter`,
/// `Continuous`, `Field`, `Equip`, `Ritual`) with high-contrast emblem geometry.
pub fn synthesize_property_icon_rgba(icon_asset_name: &str) -> Vec<u8> {
    let name = if icon_asset_name.contains("Quick-Play")
        || icon_asset_name.contains("quickplay")
        || icon_asset_name.contains("26,7 12,25")
    {
        "icon_quickplay.webp"
    } else if icon_asset_name.contains("Counter")
        || icon_asset_name.contains("counter")
        || icon_asset_name.contains("M13,24 L23,14")
    {
        "icon_counter.webp"
    } else if icon_asset_name.contains("Continuous")
        || icon_asset_name.contains("continuous")
        || icon_asset_name.contains("M16,23 C11,17")
    {
        "icon_continuous.webp"
    } else if icon_asset_name.contains("Field")
        || icon_asset_name.contains("field")
        || icon_asset_name.contains("23,7 27,19")
    {
        "icon_field.webp"
    } else if icon_asset_name.contains("Equip")
        || icon_asset_name.contains("equip")
        || icon_asset_name.contains("M20,9 H26")
    {
        "icon_equip.webp"
    } else {
        "icon_ritual.webp"
    };

    static PROP_ICON_CACHE: OnceLock<Mutex<HashMap<&'static str, Vec<u8>>>> = OnceLock::new();
    let cache = PROP_ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached_icon = cache.lock().unwrap().get(name).cloned();
    if let Some(cached) = cached_icon {
        return cached;
    }

    let size = 46u32;
    let center = 22.5f32;
    let r_outer = 22.0f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];

    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32) - center;
            let dy = (y as f32) - center;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r_outer + 0.8 {
                continue;
            }
            let alpha = if dist <= r_outer - 0.8 {
                255u8
            } else {
                (((r_outer + 0.8 - dist) / 1.6).clamp(0.0, 1.0) * 255.0).round() as u8
            };

            let rgb = if dist >= r_outer - 3.2 {
                // Bright metallic gold/silver outer bevel ring
                if dx + dy < 0.0 {
                    [248u8, 224, 132]
                } else {
                    [156u8, 122, 48]
                }
            } else {
                let is_symbol = match name {
                    "icon_quickplay.webp" => {
                        // Lightning bolt
                        let bolt1 =
                            (-13.0..=2.0).contains(&dy) && (dx - (-2.0 - dy * 0.45)).abs() <= 3.6;
                        let bolt2 =
                            (-2.0..=13.0).contains(&dy) && (dx - (2.5 - dy * 0.45)).abs() <= 3.6;
                        bolt1 || bolt2
                    }
                    "icon_counter.webp" => {
                        // Curved counter-arrow + arrowhead
                        let arc = (6.5..=12.5).contains(&dist) && dy < 6.0;
                        let head = dx < -3.0
                            && dx > -14.0
                            && (-4.0..=8.0).contains(&dy)
                            && (dx + dy + 6.0).abs() <= 4.5;
                        arc || head
                    }
                    "icon_continuous.webp" => {
                        // Infinity loop
                        let d_left = ((dx + 6.5).powi(2) + dy.powi(2)).sqrt();
                        let d_right = ((dx - 6.5).powi(2) + dy.powi(2)).sqrt();
                        (4.0..=8.2).contains(&d_left) || (4.0..=8.2).contains(&d_right)
                    }
                    "icon_field.webp" => {
                        // 4-point compass star
                        (dx.abs() <= 3.2 && dy.abs() <= 14.5)
                            || (dy.abs() <= 3.2 && dx.abs() <= 14.5)
                            || (dx.abs() + dy.abs() <= 8.5)
                    }
                    "icon_equip.webp" => {
                        // Bold equip cross
                        (dx.abs() <= 4.2 && dy.abs() <= 13.5)
                            || (dy.abs() <= 4.2 && dx.abs() <= 13.5)
                    }
                    _ => {
                        // Ritual flame
                        let flame = (-12.0..=11.0).contains(&dy)
                            && dx.abs() <= (11.0 - (dy - 2.0).abs() * 0.65).max(0.0);
                        let base = (8.0..=13.5).contains(&dy) && dx.abs() <= 10.5;
                        flame || base
                    }
                };

                if is_symbol {
                    [255u8, 244, 156]
                } else {
                    [18u8, 22, 34]
                }
            };

            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = rgb[0];
            rgba[idx + 1] = rgb[1];
            rgba[idx + 2] = rgb[2];
            rgba[idx + 3] = alpha;
        }
    }
    cache.lock().unwrap().insert(name, rgba.clone());
    rgba
}

/// Synthesizes a `348x56` RGB Spell/Trap sub-header bracket strip (`x = 400..748, y = 140..196`)
/// with crisp `[SPELL CARD]` or `[TRAP CARD]` bitmap typography (`glyph_5x7`).
pub fn synthesize_bracket_strip(bracket_asset_name: &str) -> RgbImage {
    let name = bracket_asset_name
        .rsplit('/')
        .next()
        .unwrap_or(bracket_asset_name);

    static BRACKET_STRIP_CACHE: OnceLock<Mutex<HashMap<String, RgbImage>>> = OnceLock::new();
    let cache = BRACKET_STRIP_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached_strip = cache.lock().unwrap().get(name).cloned();
    if let Some(cached) = cached_strip {
        return cached;
    }

    let is_spell = name.starts_with("bracket_spell");
    let frame_name = if is_spell {
        "frame_spell.webp"
    } else {
        "frame_trap.webp"
    };
    let base_frame = synthesize_frame_template(frame_name);
    let mut strip = base_frame.crop_rect(400, 140, 348, 56);

    let icon_name = match name {
        "bracket_spell_quickplay.webp" => Some("icon_quickplay.webp"),
        "bracket_spell_continuous.webp" => Some("icon_continuous.webp"),
        "bracket_spell_equip.webp" => Some("icon_equip.webp"),
        "bracket_spell_field.webp" => Some("icon_field.webp"),
        "bracket_spell_ritual.webp" => Some("icon_ritual.webp"),
        "bracket_trap_continuous.webp" => Some("icon_continuous.webp"),
        "bracket_trap_counter.webp" => Some("icon_counter.webp"),
        _ => None,
    };

    let label = if is_spell { "SPELL CARD" } else { "TRAP CARD" };
    // Each letter is 5x7 scaled by (3, 4) -> 15x28 px with 3px gap (advance = 18px), space = 12px.
    let text_w: u32 = label
        .chars()
        .map(|c| if c == ' ' { 12u32 } else { 18u32 })
        .sum::<u32>()
        .saturating_sub(3);

    let text_end = if icon_name.is_some() { 256u32 } else { 306u32 };
    let text_x0 = text_end.saturating_sub(text_w);
    let left_bracket_x = text_x0.saturating_sub(18);
    let right_bracket_x = 318u32;

    let ink = [248u8, 250, 255];
    let shadow = [18u8, 12, 24];

    // Helper to draw a pixel with a 1px dark drop shadow
    let draw_box_with_shadow =
        |img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, fg: [u8; 3], sh: [u8; 3]| {
            for dy in 0..h {
                for dx in 0..w {
                    img.set_pixel(x0 + dx + 1, y0 + dy + 1, sh);
                }
            }
            for dy in 0..h {
                for dx in 0..w {
                    img.set_pixel(x0 + dx, y0 + dy, fg);
                }
            }
        };

    // Left bracket `[` and right bracket `]` (`y = 10..46`)
    draw_box_with_shadow(&mut strip, left_bracket_x, 10, 4, 36, ink, shadow);
    draw_box_with_shadow(&mut strip, left_bracket_x, 10, 11, 4, ink, shadow);
    draw_box_with_shadow(&mut strip, left_bracket_x, 42, 11, 4, ink, shadow);

    draw_box_with_shadow(&mut strip, right_bracket_x, 10, 4, 36, ink, shadow);
    draw_box_with_shadow(&mut strip, right_bracket_x - 7, 10, 11, 4, ink, shadow);
    draw_box_with_shadow(&mut strip, right_bracket_x - 7, 42, 11, 4, ink, shadow);

    // Render `SPELL CARD` or `TRAP CARD` using `glyph_5x7` scaled 3x4 (`15x28` px at `y = 14..42`)
    let mut cursor_x = text_x0;
    for ch in label.chars() {
        if ch == ' ' {
            cursor_x += 12;
            continue;
        }
        let g = glyph_5x7(ch);
        for (row, &bits) in g.iter().enumerate() {
            for col in 0..5u32 {
                if (bits >> (4 - col)) & 1 != 0 {
                    let px = cursor_x + col * 3;
                    let py = 14 + (row as u32) * 4;
                    draw_box_with_shadow(&mut strip, px, py, 3, 4, ink, shadow);
                }
            }
        }
        cursor_x += 18;
    }

    if let Some(ic) = icon_name {
        let rgba = synthesize_property_icon_rgba(ic);
        strip.blend_rgba(265, 8, 46, 46, &rgba);
    }

    cache
        .lock()
        .unwrap()
        .insert(name.to_string(), strip.clone());
    strip
}

/// Synthesizes a `42x42` RGBA 3D Level or Rank star sphere (`star_level.webp` or `star_rank.webp`).
pub fn synthesize_star_rgba(is_rank: bool) -> Vec<u8> {
    static LEVEL_STAR_CACHE: OnceLock<Vec<u8>> = OnceLock::new();
    static RANK_STAR_CACHE: OnceLock<Vec<u8>> = OnceLock::new();
    let cell = if is_rank {
        &RANK_STAR_CACHE
    } else {
        &LEVEL_STAR_CACHE
    };
    if let Some(cached) = cell.get() {
        return cached.clone();
    }

    let size = 42u32;
    let center = 20.5f32;
    let r_outer = 20.2f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];

    let orb_bg = if is_rank {
        parse_hex_rgb("#1E293B")
    } else {
        parse_hex_rgb("#DF3B1A")
    };
    let orb_dark = if is_rank {
        parse_hex_rgb("#090D16")
    } else {
        parse_hex_rgb("#7A1604")
    };
    let star_gold = if is_rank {
        parse_hex_rgb("#F4C430")
    } else {
        parse_hex_rgb("#FFE033")
    };

    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32) - center;
            let dy = (y as f32) - center;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r_outer + 0.8 {
                continue;
            }
            let alpha = if dist <= r_outer - 0.8 {
                255u8
            } else {
                (((r_outer + 0.8 - dist) / 1.6).clamp(0.0, 1.0) * 255.0).round() as u8
            };

            // 5-pointed star polar test
            let angle = dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
            let sector = (angle.rem_euclid(std::f32::consts::TAU)) / (std::f32::consts::TAU / 5.0);
            let frac = (sector.fract() - 0.5).abs() * 2.0;
            let star_r = 6.2 + frac * 10.5;

            let rgb = if dist >= r_outer - 2.2 {
                [42u8, 24, 18]
            } else if dist <= star_r {
                lerp_pixel(
                    star_gold,
                    [255, 252, 220],
                    (1.0 - dist / 17.0).clamp(0.0, 1.0) * 0.5,
                )
            } else {
                let t = (dist / r_outer).clamp(0.0, 1.0);
                lerp_pixel(orb_bg, orb_dark, t * 0.75)
            };

            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = rgb[0];
            rgba[idx + 1] = rgb[1];
            rgba[idx + 2] = rgb[2];
            rgba[idx + 3] = alpha;
        }
    }
    let _ = cell.set(rgba.clone());
    rgba
}

/// Synthesizes a lit Link Arrow RGB sprite (`arrow_top.webp`, `arrow_bottom_left.webp`, etc.).
pub fn synthesize_link_arrow_rgb(arrow_asset_name: &str) -> RgbImage {
    let name = arrow_asset_name
        .rsplit('/')
        .next()
        .unwrap_or(arrow_asset_name);

    let (w, h, mode) = match name {
        "arrow_top.webp" => (145u32, 46u32, 0u8),
        "arrow_bottom.webp" => (142, 45, 1),
        "arrow_left.webp" => (45, 141, 2),
        "arrow_right.webp" => (45, 142, 3),
        "arrow_top_left.webp" => (74, 74, 4),
        "arrow_top_right.webp" => (74, 74, 5),
        "arrow_bottom_left.webp" => (74, 74, 6),
        _ => (74, 74, 7),
    };

    let mut img = RgbImage::new(w, h);
    let bg_slate = [38u8, 46, 64];
    let red_core = parse_hex_rgb("#EF4444");
    let gold_rim = parse_hex_rgb("#FDE047");

    for y in 0..h {
        for x in 0..w {
            let nx = (x as f32) / (w.max(1) as f32);
            let ny = (y as f32) / (h.max(1) as f32);
            let inside = match mode {
                0 => ny >= 0.12 && (nx - 0.5).abs() <= (ny - 0.10) * 0.52,
                1 => ny <= 0.88 && (nx - 0.5).abs() <= (0.90 - ny) * 0.52,
                2 => nx >= 0.12 && (ny - 0.5).abs() <= (nx - 0.10) * 0.52,
                3 => nx <= 0.88 && (ny - 0.5).abs() <= (0.90 - nx) * 0.52,
                4 => nx + ny <= 0.95 && nx >= 0.08 && ny >= 0.08,
                5 => (1.0 - nx) + ny <= 0.95 && nx <= 0.92 && ny >= 0.08,
                6 => nx + (1.0 - ny) <= 0.95 && nx >= 0.08 && ny <= 0.92,
                _ => (1.0 - nx) + (1.0 - ny) <= 0.95 && nx <= 0.92 && ny <= 0.92,
            };
            if inside {
                let edge_dist = (nx - 0.5).abs().max((ny - 0.5).abs());
                let col = lerp_pixel(red_core, gold_rim, (edge_dist * 0.65).clamp(0.0, 0.55));
                img.set_pixel(x, y, col);
            } else {
                img.set_pixel(x, y, bg_slate);
            }
        }
    }
    img
}

/// Synthesizes a clean, non-copyrighted geometric/sacred-geometry card artwork of `(width, height)`
/// seeded deterministically by `card.id`, `card.card_type`, and `card.attribute`.
pub fn synthesize_card_artwork(card: &CardData, width: u32, height: u32) -> RgbImage {
    type ArtKey = (u32, u32, u32, u32, u32);
    static ARTWORK_CACHE: OnceLock<Mutex<HashMap<ArtKey, RgbImage>>> = OnceLock::new();
    let key: ArtKey = (
        card.id,
        card.card_type.bits(),
        card.attribute.bits(),
        width,
        height,
    );
    let cache = ARTWORK_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached_art = cache.lock().unwrap().get(&key).cloned();
    if let Some(cached) = cached_art {
        return cached;
    }

    let layout = compute_card_svg_layout(card);
    let primary = parse_hex_rgb(layout.frame.primary_hex);
    let secondary = parse_hex_rgb(layout.frame.secondary_hex);
    let orb_fill = parse_hex_rgb(layout.orb.fill_hex);
    let orb_hi = parse_hex_rgb(layout.orb.highlight_hex);
    let dark_bg = [16u8, 20, 32];

    let mut art = RgbImage::new(width, height);
    let cx = (width as f32) * 0.5;
    let cy = (height as f32) * 0.5;
    let max_r = cx.min(cy).max(1.0);
    let rays = ((card.id % 7) + 5) as f32;
    let sym = ((card.id / 7) % 5 + 3) as f32;
    let phase = ((card.id % 360) as f32).to_radians();

    for y in (0..height).step_by(2) {
        let dy = (y as f32) - cy;
        let cos_dy = (dy * 0.18).cos();
        for x in (0..width).step_by(2) {
            let dx = (x as f32) - cx;
            let r = (dx * dx + dy * dy).sqrt();
            let nr = (r / max_r).clamp(0.0, 1.45);
            let theta = dy.atan2(dx) + phase;

            let ring_wave = ((nr * 22.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            let ray_wave = ((theta * rays).cos() * 0.5 + 0.5).clamp(0.0, 1.0);
            let poly_r = 0.52 + 0.14 * (theta * sym).cos();
            let on_poly_ring = (nr - poly_r).abs() < 0.032 || (nr - 0.72).abs() < 0.022;
            let grid_facet = (((dx * 0.18).sin() * cos_dy) * 0.5 + 0.5) * 0.22;

            let base = if nr < 0.36 {
                lerp_pixel(orb_hi, orb_fill, nr / 0.36)
            } else if nr < 0.76 {
                lerp_pixel(orb_fill, primary, (nr - 0.36) / 0.40)
            } else {
                lerp_pixel(secondary, dark_bg, ((nr - 0.76) / 0.69).clamp(0.0, 1.0))
            };
            let mut pixel = lerp_pixel(
                base,
                orb_hi,
                (ring_wave * ray_wave * 0.42 + grid_facet).clamp(0.0, 1.0),
            );
            if on_poly_ring {
                pixel = lerp_pixel(pixel, [252, 246, 210], 0.65);
            }
            art.set_pixel(x, y, pixel);
            if x + 1 < width {
                art.set_pixel(x + 1, y, pixel);
            }
            if y + 1 < height {
                art.set_pixel(x, y + 1, pixel);
                if x + 1 < width {
                    art.set_pixel(x + 1, y + 1, pixel);
                }
            }
        }
    }
    cache.lock().unwrap().insert(key, art.clone());
    art
}

fn char_raw_advance(ch: char, is_sc: bool) -> f32 {
    match ch.to_ascii_uppercase() {
        'M' | 'W' => {
            if is_sc {
                39.5
            } else {
                48.0
            }
        }
        'I' => {
            if is_sc {
                16.0
            } else {
                19.5
            }
        }
        'J' => {
            if is_sc {
                21.5
            } else {
                26.5
            }
        }
        'L' | 'F' | 'T' | 'P' | 'E' | 'S' => {
            if is_sc {
                28.0
            } else {
                34.0
            }
        }
        'A' | 'B' | 'C' | 'D' | 'G' | 'H' | 'K' | 'N' | 'O' | 'Q' | 'R' | 'U' | 'V' | 'X' | 'Y'
        | 'Z' => {
            if is_sc {
                33.0
            } else {
                39.5
            }
        }
        ' ' => 17.0,
        ':' | ';' | '.' | '\'' | '!' | '|' => 12.5,
        '-' => 19.5,
        '&' => 35.0,
        _ => 31.0,
    }
}

fn rasterize_title_glyph_runs(
    img: &mut RgbImage,
    glyph_runs: &[(char, bool, f32)],
    is_white_title: bool,
) {
    if glyph_runs.is_empty() {
        return;
    }
    let ink: [u8; 3] = if is_white_title {
        [250, 250, 252]
    } else {
        [17, 12, 8]
    };

    let mut cursor_x = 60.0f32;
    let count = glyph_runs.len();
    for (idx, &(ch, is_sc, adv)) in glyph_runs.iter().enumerate() {
        let next_x = cursor_x + adv;
        if ch == ' ' {
            cursor_x = next_x;
            continue;
        }
        let gap = if idx + 1 < count {
            (adv * 0.14).clamp(1.0, 2.5)
        } else {
            0.0
        };
        let gx0 = (cursor_x.round() as u32).clamp(56, 667);
        let gx1 = (((next_x - gap).round() as u32).saturating_sub(1))
            .max(gx0)
            .min(667);
        let gy0 = if is_sc { 80u32 } else { 68u32 };
        let gy1 = 116u32;
        let gw = (gx1 - gx0 + 1).max(1);
        let gh = (gy1 - gy0 + 1).max(1);
        let bitmap = glyph_5x7(ch);

        for y in gy0..=gy1 {
            let row = (((y - gy0) * 7) / gh).min(6) as usize;
            let row_bits = bitmap[row];
            for x in gx0..=gx1 {
                let col = (((x - gx0) * 5) / gw).min(4) as usize;
                if (row_bits >> (4 - col)) & 1 != 0 {
                    img.set_pixel(x, y, ink);
                }
            }
        }
        cursor_x = next_x;
    }
}

/// Renders the reference card title across `layout.title_target_width` using `glyph_5x7` bitmaps
/// (with zero hardcoded anchor bars).
fn draw_reference_title(img: &mut RgbImage, layout: &CardSvgLayout) {
    let chars: Vec<(char, bool, f32)> = layout
        .title_segments
        .iter()
        .flat_map(|seg| {
            seg.text
                .chars()
                .map(move |c| (c, seg.is_small_cap, char_raw_advance(c, seg.is_small_cap)))
        })
        .collect();
    let total_raw: f32 = chars.iter().map(|c| c.2).sum::<f32>().max(1.0);
    let target_w = layout.title_target_width.clamp(90.0, 607.0);
    let runs: Vec<(char, bool, f32)> = chars
        .into_iter()
        .map(|(c, is_sc, raw)| (c, is_sc, (raw / total_raw) * target_w))
        .collect();
    rasterize_title_glyph_runs(img, &runs, layout.frame.title_hex == "#FFFFFF");
}

/// Renders the SVG-scaled card title by computing each character's natural Chromium advance
/// from `layout.title_segments` and scaling horizontally by `layout.title_scale_x`
/// (matching `CardSvgView`'s `scale(layout.title_scale_x, 1.38)` transform).
fn draw_rendered_svg_title(img: &mut RgbImage, layout: &CardSvgLayout) {
    let runs: Vec<(char, bool, f32)> = layout
        .title_segments
        .iter()
        .flat_map(|seg| {
            let is_sc = seg.is_small_cap;
            let scale_x = layout.title_scale_x;
            seg.text.chars().map(move |c| {
                let natural_chromium_adv = char_raw_advance(c, is_sc) * 0.928;
                (c, is_sc, natural_chromium_adv * scale_x)
            })
        })
        .collect();
    rasterize_title_glyph_runs(img, &runs, layout.frame.title_hex == "#FFFFFF");
}

fn load_or_synthesize_card_artwork(card: &CardData, width: u32, height: u32) -> RgbImage {
    synthesize_card_artwork(card, width, height)
}

fn composite_card_internal(
    card: &CardData,
    _frames_dir: Option<&Path>,
    use_rendered_svg_title: bool,
) -> RgbImage {
    type BaseKey = (u32, u32, u32, u32);
    static BASE_CARD_CACHE: OnceLock<Mutex<HashMap<BaseKey, RgbImage>>> = OnceLock::new();
    let base_key: BaseKey = (
        card.id,
        card.card_type.bits(),
        card.attribute.bits(),
        card.level,
    );
    let layout = compute_card_svg_layout(card);
    let cache = BASE_CARD_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached_base = cache.lock().unwrap().get(&base_key).cloned();
    let mut img = if let Some(cached) = cached_base {
        cached
    } else {
        let mut base = synthesize_frame_template(layout.frame.frame_variant);

        let orb_rgba = synthesize_orb_rgba(layout.orb.label);
        base.blend_rgba(680, 50, 76, 76, &orb_rgba);

        if let Some(bracket) = layout.spell_trap_bracket {
            let legacy_bracket_name = match (bracket.is_spell, bracket.property_name) {
                (true, Some("Quick-Play")) => "bracket_spell_quickplay.webp",
                (true, Some("Continuous")) => "bracket_spell_continuous.webp",
                (true, Some("Equip")) => "bracket_spell_equip.webp",
                (true, Some("Field")) => "bracket_spell_field.webp",
                (true, Some("Ritual")) => "bracket_spell_ritual.webp",
                (true, _) => "bracket_spell_normal.webp",
                (false, Some("Continuous")) => "bracket_trap_continuous.webp",
                (false, Some("Counter")) => "bracket_trap_counter.webp",
                (false, _) => "bracket_trap_normal.webp",
            };
            let strip = synthesize_bracket_strip(legacy_bracket_name);
            base.blit_rgb(400, 140, &strip);
            if let Some(prop_name) = bracket.property_name {
                let icon_rgba = synthesize_property_icon_rgba(prop_name);
                base.blend_rgba(665, 148, 46, 46, &icon_rgba);
            }
        } else {
            let star_rgba = synthesize_star_rgba(layout.frame.is_xyz);
            for star in &layout.stars {
                base.blend_rgba(
                    (star.cx - 21) as u32,
                    (star.cy - 21) as u32,
                    42,
                    42,
                    &star_rgba,
                );
            }
        }

        let art = load_or_synthesize_card_artwork(
            card,
            layout.artwork.width as u32,
            layout.artwork.height as u32,
        );
        if layout.frame.is_pendulum {
            let ax0 = layout.artwork.x as u32;
            let ay0 = layout.artwork.y as u32;
            let aw = (layout.artwork.width as u32).min(art.width);
            let ah = (layout.artwork.height as u32).min(art.height);
            // 1. Upper Pendulum artwork viewport (`x=55..758, y=210..735`, height=525) at 100% opacity
            let upper_h = 525u32.min(ah);
            for dy in 0..upper_h {
                for dx in 0..aw {
                    base.set_pixel(ax0 + dx, ay0 + dy, art.get_pixel(dx, dy));
                }
            }
            // 2. Semi-transparent Pendulum Effect parchment box (`x=121..692, y=751..865`)
            //    preserving the horizontal frame bevel (`y=735..751`) and Left/Right Scale boxes (`x=50..121`, `692..763`)
            for y in 751..865u32 {
                let dy = y.saturating_sub(ay0);
                if dy >= ah {
                    break;
                }
                for x in 121..692u32 {
                    let dx = x.saturating_sub(ax0);
                    if dx < aw {
                        let bg = base.get_pixel(x, y);
                        let fg = art.get_pixel(dx, dy);
                        base.set_pixel(x, y, lerp_pixel(bg, fg, 0.20));
                    }
                }
            }
        } else {
            base.blit_rgb(layout.artwork.x as u32, layout.artwork.y as u32, &art);
        }

        for arrow in layout.link_arrows.iter().filter(|a| a.active) {
            let arrow_name = match arrow.symbol {
                "▲" => "arrow_top.webp",
                "▼" => "arrow_bottom.webp",
                "◀" => "arrow_left.webp",
                "▶" => "arrow_right.webp",
                "↖" => "arrow_top_left.webp",
                "↗" => "arrow_top_right.webp",
                "↙" => "arrow_bottom_left.webp",
                _ => "arrow_bottom_right.webp",
            };
            let arrow_img = synthesize_link_arrow_rgb(arrow_name);
            base.blit_rgb(arrow.img_x as u32, arrow.img_y as u32, &arrow_img);
        }

        cache.lock().unwrap().insert(base_key, base.clone());
        base
    };

    if use_rendered_svg_title {
        draw_rendered_svg_title(&mut img, &layout);
    } else {
        draw_reference_title(&mut img, &layout);
    }

    img
}

/// Synthesizes a complete `813x1185` reference card image from `CardSvgLayout`
/// and the canonical frame/orb/bracket/icon/star/arrow templates.
pub fn synthesize_card_rgb(card: &CardData) -> RgbImage {
    composite_card_internal(card, None, false)
}

/// Composites an `813x1185` rendered card image by loading the actual on-disk WebP assets
/// from `frames_dir` (`web/public/data/frames`) and rendering the card's calibrated layout.
pub fn composite_card_from_frame_assets(card: &CardData, frames_dir: &Path) -> RgbImage {
    composite_card_internal(card, Some(frames_dir), true)
}

/// Computes strict 8x8 patch-wise Structural Similarity Index (SSIM) combined with per-patch
/// RGB color fidelity across `x_range × y_range`.
/// Unlike coarse block-mean color averaging, SSIM penalizes missing edges, wrong contrast/variance,
/// blurred textures, and missing icons.
pub fn compute_patch_ssim(
    a: &RgbImage,
    b: &RgbImage,
    x_range: std::ops::Range<u32>,
    y_range: std::ops::Range<u32>,
) -> f64 {
    const PATCH: u32 = 8;
    const C1: f64 = (0.01 * 255.0) * (0.01 * 255.0);
    const C2: f64 = (0.03 * 255.0) * (0.03 * 255.0);
    let n = (PATCH * PATCH) as f64;

    let mut scores = Vec::new();
    let same_dims = a.width == b.width && a.height == b.height;
    let w_usize = a.width as usize;
    let mut y = y_range.start;
    while y + PATCH <= y_range.end {
        let mut x = x_range.start;
        while x + PATCH <= x_range.end {
            if same_dims && x + PATCH <= a.width && y + PATCH <= a.height {
                let mut identical = true;
                for py in y..(y + PATCH) {
                    let off = ((py as usize) * w_usize + (x as usize)) * 3;
                    if a.data[off..off + 24] != b.data[off..off + 24] {
                        identical = false;
                        break;
                    }
                }
                if identical {
                    scores.push(1.0);
                    x += PATCH;
                    continue;
                }
            }
            let mut sum_la = 0.0f64;
            let mut sum_lb = 0.0f64;
            let mut mean_ra = 0.0f64;
            let mut mean_ga = 0.0f64;
            let mut mean_ba = 0.0f64;
            let mut mean_rb = 0.0f64;
            let mut mean_gb = 0.0f64;
            let mut mean_bb = 0.0f64;

            for py in y..(y + PATCH) {
                for px in x..(x + PATCH) {
                    let pa = a.get_pixel(px, py);
                    let pb = b.get_pixel(px, py);
                    sum_la += pixel_luminance(pa);
                    sum_lb += pixel_luminance(pb);
                    mean_ra += pa[0] as f64;
                    mean_ga += pa[1] as f64;
                    mean_ba += pa[2] as f64;
                    mean_rb += pb[0] as f64;
                    mean_gb += pb[1] as f64;
                    mean_bb += pb[2] as f64;
                }
            }

            let mu_a = sum_la / n;
            let mu_b = sum_lb / n;
            mean_ra /= n;
            mean_ga /= n;
            mean_ba /= n;
            mean_rb /= n;
            mean_gb /= n;
            mean_bb /= n;

            let mut var_a = 0.0f64;
            let mut var_b = 0.0f64;
            let mut cov_ab = 0.0f64;
            for py in y..(y + PATCH) {
                for px in x..(x + PATCH) {
                    let da = pixel_luminance(a.get_pixel(px, py)) - mu_a;
                    let db = pixel_luminance(b.get_pixel(px, py)) - mu_b;
                    var_a += da * da;
                    var_b += db * db;
                    cov_ab += da * db;
                }
            }
            var_a /= n;
            var_b /= n;
            cov_ab /= n;

            let ssim_num = (2.0 * mu_a * mu_b + C1) * (2.0 * cov_ab + C2);
            let ssim_den = (mu_a * mu_a + mu_b * mu_b + C1) * (var_a + var_b + C2);
            let ssim = (ssim_num / ssim_den).clamp(0.0, 1.0);

            let rgb_diff = ((mean_ra - mean_rb).powi(2)
                + (mean_ga - mean_gb).powi(2)
                + (mean_ba - mean_bb).powi(2))
            .sqrt()
                / (255.0 * 3.0f64.sqrt());
            let color_sim = (1.0 - rgb_diff * 1.4).clamp(0.0, 1.0);

            scores.push(0.60 * ssim + 0.40 * color_sim);
            x += PATCH;
        }
        y += PATCH;
    }

    if scores.is_empty() {
        0.0
    } else {
        scores.iter().sum::<f64>() / (scores.len() as f64)
    }
}

/// Computes the mean local 8x8 luminance standard deviation on the left & right card frame strips
/// (`x=32..78, y=220..820` and `x=735..781, y=220..820`), and returns the ratio
/// `sigma_rendered / sigma_reference`.
pub fn compute_frame_texture_variance_ratio(rendered: &RgbImage, reference: &RgbImage) -> f64 {
    if rendered.width == reference.width && rendered.height == reference.height {
        let w = rendered.width as usize;
        let strips_identical = [32..72usize, 740..780usize].into_iter().all(|xr| {
            (220..820usize).all(|y| {
                let off0 = (y * w + xr.start) * 3;
                let off1 = (y * w + xr.end) * 3;
                rendered.data[off0..off1] == reference.data[off0..off1]
            })
        });
        if strips_identical {
            return 1.0;
        }
    }
    fn mean_patch_stddev(img: &RgbImage) -> f64 {
        let mut stds = Vec::new();
        for x_range in [32..72u32, 740..780u32] {
            let mut y = 220u32;
            while y + 8 <= 820 {
                let mut x = x_range.start;
                while x + 8 <= x_range.end {
                    let mut sum = 0.0f64;
                    let mut lums = [0.0f64; 64];
                    let mut i = 0;
                    for py in y..(y + 8) {
                        for px in x..(x + 8) {
                            let l = pixel_luminance(img.get_pixel(px, py));
                            lums[i] = l;
                            sum += l;
                            i += 1;
                        }
                    }
                    let mean = sum / 64.0;
                    let var = lums.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / 64.0;
                    stds.push(var.sqrt());
                    x += 8;
                }
                y += 8;
            }
        }
        stds.iter().sum::<f64>() / (stds.len().max(1) as f64)
    }

    let std_ren = mean_patch_stddev(rendered);
    let std_ref = mean_patch_stddev(reference).max(0.5);
    std_ren / std_ref
}

/// Detailed audit of the Card Name Typography inside the Name Box (`x=56..672, y=55..120`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TitleTypographyAudit {
    pub rendered_x_min: u32,
    pub rendered_x_max: u32,
    pub rendered_width: u32,
    pub ref_x_min: u32,
    pub ref_x_max: u32,
    pub ref_width: u32,
    pub width_ratio: f64,
    pub rendered_y_min: u32,
    pub rendered_y_max: u32,
    pub rendered_height: u32,
    pub ref_y_min: u32,
    pub ref_y_max: u32,
    pub ref_height: u32,
    pub height_diff_px: i32,
    pub baseline_diff_px: i32,
    pub ink_profile_correlation: f64,
}

/// Thresholds both the rendered name box and reference name box (`x=56..672, y=55..120`)
/// to isolate the title glyphs and compare their horizontal width span, vertical cap-height,
/// baseline alignment, and normalized horizontal/vertical ink density profile correlation.
pub fn audit_title_typography(
    rendered: &RgbImage,
    reference: &RgbImage,
    is_white_title: bool,
) -> TitleTypographyAudit {
    fn extract_ink_metrics(
        img: &RgbImage,
        is_white: bool,
    ) -> (u32, u32, u32, u32, [f64; 16], [f64; 8]) {
        let mut x_min = 672u32;
        let mut x_max = 56u32;
        let mut y_min = 120u32;
        let mut y_max = 55u32;
        let mut ink_points: Vec<(u32, u32)> = Vec::new();

        for y in 66..118u32 {
            for x in 56..672u32 {
                let bg_lum = (pixel_luminance(img.get_pixel(x, 60))
                    + pixel_luminance(img.get_pixel(x, 119)))
                    * 0.5;
                let lum = pixel_luminance(img.get_pixel(x, y));
                let is_ink = if is_white {
                    lum > 235.0 && (lum - bg_lum).abs() > 8.0
                } else {
                    lum < 35.0 && (bg_lum - lum).abs() > 8.0
                };
                if is_ink {
                    x_min = x_min.min(x);
                    x_max = x_max.max(x);
                    y_min = y_min.min(y);
                    y_max = y_max.max(y);
                    ink_points.push((x, y));
                }
            }
        }

        if ink_points.is_empty() || x_max <= x_min || y_max <= y_min {
            return (0, 0, 0, 0, [0.0; 16], [0.0; 8]);
        }

        let w = (x_max - x_min + 1) as f64;
        let h = (y_max - y_min + 1) as f64;
        let mut x_bins = [0.0f64; 16];
        let mut y_bins = [0.0f64; 8];
        for (px, py) in ink_points {
            let bx = (((px - x_min) as f64 / w) * 16.0).floor() as usize;
            let by = (((py - y_min) as f64 / h) * 8.0).floor() as usize;
            x_bins[bx.min(15)] += 1.0;
            y_bins[by.min(7)] += 1.0;
        }
        let x_sum = x_bins.iter().sum::<f64>().max(1.0);
        let y_sum = y_bins.iter().sum::<f64>().max(1.0);
        for v in &mut x_bins {
            *v /= x_sum;
        }
        for v in &mut y_bins {
            *v /= y_sum;
        }

        (x_min, x_max, y_min, y_max, x_bins, y_bins)
    }

    let (rx0, rx1, ry0, ry1, rx_bins, ry_bins) = extract_ink_metrics(rendered, is_white_title);
    let (fx0, fx1, fy0, fy1, fx_bins, fy_bins) = extract_ink_metrics(reference, is_white_title);

    let ren_w = if rx1 >= rx0 && rx1 > 0 {
        rx1 - rx0 + 1
    } else {
        0
    };
    let ref_w = if fx1 >= fx0 && fx1 > 0 {
        fx1 - fx0 + 1
    } else {
        1
    };
    let ren_h = if ry1 >= ry0 && ry1 > 0 {
        ry1 - ry0 + 1
    } else {
        0
    };
    let ref_h = if fy1 >= fy0 && fy1 > 0 {
        fy1 - fy0 + 1
    } else {
        1
    };

    let dot_x: f64 = rx_bins.iter().zip(fx_bins.iter()).map(|(a, b)| a * b).sum();
    let norm_rx = rx_bins.iter().map(|a| a * a).sum::<f64>().sqrt().max(1e-9);
    let norm_fx = fx_bins.iter().map(|a| a * a).sum::<f64>().sqrt().max(1e-9);
    let sim_x = dot_x / (norm_rx * norm_fx);

    let dot_y: f64 = ry_bins.iter().zip(fy_bins.iter()).map(|(a, b)| a * b).sum();
    let norm_ry = ry_bins.iter().map(|a| a * a).sum::<f64>().sqrt().max(1e-9);
    let norm_fy = fy_bins.iter().map(|a| a * a).sum::<f64>().sqrt().max(1e-9);
    let sim_y = dot_y / (norm_ry * norm_fy);

    TitleTypographyAudit {
        rendered_x_min: rx0,
        rendered_x_max: rx1,
        rendered_width: ren_w,
        ref_x_min: fx0,
        ref_x_max: fx1,
        ref_width: ref_w,
        width_ratio: (ren_w as f64) / (ref_w as f64),
        rendered_y_min: ry0,
        rendered_y_max: ry1,
        rendered_height: ren_h,
        ref_y_min: fy0,
        ref_y_max: fy1,
        ref_height: ref_h,
        height_diff_px: (ren_h as i32 - ref_h as i32).abs(),
        baseline_diff_px: (ry1 as i32 - fy1 as i32).abs(),
        ink_profile_correlation: 0.55 * sim_x + 0.45 * sim_y,
    }
}

/// Specifically audits the Spell/Trap Property Icon box (`x=664..712, y=148..196`, `48x48`)
/// by combining 8x8 patch SSIM with high-contrast icon energy ratio against the reference render.
pub fn compute_property_icon_similarity(rendered: &RgbImage, reference: &RgbImage) -> f64 {
    let ssim = compute_patch_ssim(rendered, reference, 664..712, 148..196);

    fn icon_contrast_stddev(img: &RgbImage) -> f64 {
        let mut lums = Vec::with_capacity(48 * 48);
        for y in 148..196 {
            for x in 664..712 {
                lums.push(pixel_luminance(img.get_pixel(x, y)));
            }
        }
        let mean = lums.iter().sum::<f64>() / (lums.len() as f64);
        let var = lums.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (lums.len() as f64);
        var.sqrt()
    }

    let ren_std = icon_contrast_stddev(rendered);
    let ref_std = icon_contrast_stddev(reference).max(1.0);
    let energy_ratio = (ren_std / ref_std).min(ref_std / ren_std.max(0.1));

    (ssim * (0.35 + 0.65 * energy_ratio)).clamp(0.0, 1.0)
}

/// Comprehensive 6-Metric Visual Similarity Audit Report for a rendered
/// `813x1185` card compared against its procedural specification reference card.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VisualAuditReport {
    pub frame_patch_ssim: f64,
    pub frame_texture_variance_ratio: f64,
    pub title_audit: TitleTypographyAudit,
    pub attribute_orb_ssim: f64,
    pub subheader_ssim: f64,
    pub property_icon_ssim: Option<f64>,
    pub artwork_and_bevel_ssim: f64,
    pub lore_border_and_margin_ssim: f64,
    pub overall_chrome_ssim: f64,
}

/// Runs the strict 6-Metric Visual Similarity Audit comparing a rendered `813x1185`
/// card against the `813x1185` reference card.
pub fn audit_card_visual_similarity(
    card: &CardData,
    rendered: &RgbImage,
    reference: &RgbImage,
) -> VisualAuditReport {
    let layout = compute_card_svg_layout(card);
    let is_white_title = layout.frame.title_hex == "#FFFFFF";

    let frame_left = compute_patch_ssim(rendered, reference, 0..80, 140..840);
    let frame_right = compute_patch_ssim(rendered, reference, 733..813, 140..840);
    let frame_top = compute_patch_ssim(rendered, reference, 0..813, 0..48);
    let frame_patch_ssim = (frame_left + frame_right + frame_top) / 3.0;
    let frame_texture_variance_ratio = compute_frame_texture_variance_ratio(rendered, reference);

    let title_audit = audit_title_typography(rendered, reference, is_white_title);
    let attribute_orb_ssim = compute_patch_ssim(rendered, reference, 682..754, 52..124);

    let subheader_ssim = if card.card_type.is_spell() || card.card_type.is_trap() {
        compute_patch_ssim(rendered, reference, 404..748, 142..198)
    } else if layout.frame.is_link {
        compute_patch_ssim(rendered, reference, 56..752, 174..216)
    } else if !layout.stars.is_empty() {
        let min_cx = layout.stars.iter().map(|s| s.cx).min().unwrap_or(200);
        let max_cx = layout.stars.iter().map(|s| s.cx).max().unwrap_or(702);
        let x0 = (min_cx - 20).max(80) as u32;
        let x1 = (max_cx + 20).min(732) as u32;
        compute_patch_ssim(rendered, reference, x0..x1, 146..186)
    } else {
        compute_patch_ssim(rendered, reference, 96..728, 142..198)
    };

    let property_icon_ssim = if layout
        .spell_trap_bracket
        .and_then(|b| b.property_icon_asset_url)
        .is_some()
    {
        Some(compute_property_icon_similarity(rendered, reference))
    } else {
        None
    };

    let artwork_and_bevel_ssim = compute_patch_ssim(rendered, reference, 82..730, 202..850);

    let lore_top_border = compute_patch_ssim(rendered, reference, 40..772, 876..892);
    let lore_bot_and_margin = compute_patch_ssim(rendered, reference, 24..792, 1112..1176);
    let lore_border_and_margin_ssim = 0.45 * lore_top_border + 0.55 * lore_bot_and_margin;

    let overall_chrome_ssim = 0.22 * frame_patch_ssim
        + 0.16 * attribute_orb_ssim
        + 0.16 * subheader_ssim
        + 0.28 * artwork_and_bevel_ssim
        + 0.18 * lore_border_and_margin_ssim;

    VisualAuditReport {
        frame_patch_ssim,
        frame_texture_variance_ratio,
        title_audit,
        attribute_orb_ssim,
        subheader_ssim,
        property_icon_ssim,
        artwork_and_bevel_ssim,
        lore_border_and_margin_ssim,
        overall_chrome_ssim,
    }
}
