//! Deriva los colores del tema a partir de la paleta del fondo.
//!
//! Solo se tocan variables de color: el resto del tema base (tipografía,
//! radios, layout, iconos) se clona intacto. La paleta se cachea por hash del
//! archivo, así que cambiar de tema no vuelve a analizar la misma imagen.

use crate::core::errors::{CoreError, FsError};
use crate::core::{PathManager, atomic_file};
use image::{ImageReader, Limits};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use tracing::warn;

const SAMPLE_SIDE: u32 = 64;
const CLUSTERS: usize = 6;
const ITERATIONS: usize = 12;
const AA_CONTRAST: f64 = 4.5;
const UI_CONTRAST: f64 = 3.0;
const MAX_DECODE_ALLOC: u64 = 128 * 1024 * 1024;
const MAX_SOURCE_DIMENSION: u32 = 8192;

const WHITE: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};
const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Rgb {
    r: u8,
    g: u8,
    b: u8,
}

impl Rgb {
    fn from_hex(value: &str) -> Option<Self> {
        let hex = value.trim().strip_prefix('#')?;
        let bytes = hex.as_bytes();
        let parse = |slice: &[u8]| {
            std::str::from_utf8(slice)
                .ok()
                .and_then(|text| u8::from_str_radix(text, 16).ok())
        };
        match bytes.len() {
            3 => Some(Self {
                r: parse(&bytes[0..1])? * 17,
                g: parse(&bytes[1..2])? * 17,
                b: parse(&bytes[2..3])? * 17,
            }),
            6 => Some(Self {
                r: parse(&bytes[0..2])?,
                g: parse(&bytes[2..4])?,
                b: parse(&bytes[4..6])?,
            }),
            _ => None,
        }
    }

    fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    fn rgb_string(self) -> String {
        format!("{},{},{}", self.r, self.g, self.b)
    }

    fn saturation(self) -> f64 {
        let max = self.r.max(self.g).max(self.b) as f64;
        let min = self.r.min(self.g).min(self.b) as f64;
        if max == 0.0 { 0.0 } else { (max - min) / max }
    }

    fn luminance(self) -> f64 {
        fn linear(channel: u8) -> f64 {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    fn distance2(self, other: Self) -> u32 {
        let dr = i32::from(self.r) - i32::from(other.r);
        let dg = i32::from(self.g) - i32::from(other.g);
        let db = i32::from(self.b) - i32::from(other.b);
        (dr * dr + dg * dg + db * db) as u32
    }
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (first, second) = (a.luminance(), b.luminance());
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn mix(from: Rgb, to: Rgb, weight: f64) -> Rgb {
    let weight = weight.clamp(0.0, 1.0);
    let channel =
        |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * weight).round() as u8;
    Rgb {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
    }
}

/// Ajusta solo la luminosidad del color hasta alcanzar el contraste pedido.
fn ensure_contrast(foreground: Rgb, background: Rgb, minimum: f64) -> Rgb {
    if contrast(foreground, background) >= minimum {
        return foreground;
    }
    let target = if background.luminance() > 0.5 {
        BLACK
    } else {
        WHITE
    };
    for step in 1..=20 {
        let candidate = mix(foreground, target, f64::from(step) / 20.0);
        if contrast(candidate, background) >= minimum {
            return candidate;
        }
    }
    target
}

fn best_on(background: Rgb) -> Rgb {
    if contrast(BLACK, background) >= contrast(WHITE, background) {
        BLACK
    } else {
        WHITE
    }
}

pub(crate) fn create_theme_from_wallpaper(
    img_path: &Path,
    base: &HashMap<String, String>,
) -> Result<HashMap<String, String>, String> {
    let palette = palette_for(img_path, base_is_light(base))?;
    Ok(derive_colors(base, &palette))
}

fn palette_for(path: &Path, light: bool) -> Result<Vec<Rgb>, String> {
    let bytes = std::fs::read(path).map_err(|e| {
        FsError::ReadFile {
            path: path.to_string_lossy().into_owned(),
            source: e,
        }
        .to_string()
    })?;
    if bytes.is_empty() {
        return Err(CoreError::Other("El fondo está vacío".into()).to_string());
    }

    let key = cache_key(&bytes, light);
    if let Some(palette) = read_cache(&key) {
        return Ok(palette);
    }

    let palette = extract_palette(&bytes)?;
    write_cache(&key, &palette);
    Ok(palette)
}

fn extract_palette(bytes: &[u8]) -> Result<Vec<Rgb>, String> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_DIMENSION);
    limits.max_image_height = Some(MAX_SOURCE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);

    let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| {
            CoreError::Other(format!("No se pudo detectar el formato: {e}")).to_string()
        })?;
    if reader.format().is_none() {
        return Err(CoreError::Other("El fondo no es una imagen compatible".into()).to_string());
    }
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| CoreError::Other(format!("No se pudo decodificar el fondo: {e}")).to_string())?
        .thumbnail(SAMPLE_SIDE, SAMPLE_SIDE)
        .to_rgb8();

    let pixels: Vec<Rgb> = image
        .pixels()
        .map(|pixel| Rgb {
            r: pixel[0],
            g: pixel[1],
            b: pixel[2],
        })
        .collect();
    Ok(kmeans(&pixels))
}

fn kmeans(pixels: &[Rgb]) -> Vec<Rgb> {
    let Some(first) = pixels.first().copied() else {
        return Vec::new();
    };
    let mut centroids = seeds(pixels);
    if centroids.is_empty() {
        return vec![first];
    }

    let mut sums = vec![[0u64; 3]; centroids.len()];
    let mut counts = vec![0u64; centroids.len()];
    for _ in 0..ITERATIONS {
        sums.fill([0; 3]);
        counts.fill(0);
        for pixel in pixels {
            let index = nearest(pixel, &centroids);
            sums[index][0] += u64::from(pixel.r);
            sums[index][1] += u64::from(pixel.g);
            sums[index][2] += u64::from(pixel.b);
            counts[index] += 1;
        }
        for (index, centroid) in centroids.iter_mut().enumerate() {
            let count = counts[index];
            let (Some(r), Some(g), Some(b)) = (
                sums[index][0].checked_div(count),
                sums[index][1].checked_div(count),
                sums[index][2].checked_div(count),
            ) else {
                continue;
            };
            *centroid = Rgb {
                r: r as u8,
                g: g as u8,
                b: b as u8,
            };
        }
    }
    centroids
}

/// Semillas por histograma de 5 bits: ordenadas por frecuencia y con desempate
/// por índice, así dos ejecuciones sobre la misma imagen dan la misma paleta.
fn seeds(pixels: &[Rgb]) -> Vec<Rgb> {
    let mut bins: HashMap<u16, u32> = HashMap::new();
    for pixel in pixels {
        let index = (u16::from(pixel.r >> 3) << 10)
            | (u16::from(pixel.g >> 3) << 5)
            | u16::from(pixel.b >> 3);
        *bins.entry(index).or_default() += 1;
    }
    let mut entries: Vec<(u16, u32)> = bins.into_iter().collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    entries
        .into_iter()
        .take(CLUSTERS)
        .map(|(index, _)| Rgb {
            r: (((index >> 10) & 31) as u8) << 3 | 4,
            g: (((index >> 5) & 31) as u8) << 3 | 4,
            b: ((index & 31) as u8) << 3 | 4,
        })
        .collect()
}

fn nearest(pixel: &Rgb, centroids: &[Rgb]) -> usize {
    centroids
        .iter()
        .enumerate()
        .min_by_key(|(_, centroid)| centroid.distance2(*pixel))
        .map(|(index, _)| index)
        .unwrap_or(0)
}

fn derive_colors(base: &HashMap<String, String>, palette: &[Rgb]) -> HashMap<String, String> {
    let mut out = base.clone();
    let Some(first) = palette.first().copied() else {
        return out;
    };

    let seed = palette
        .iter()
        .copied()
        .max_by(|a, b| a.saturation().total_cmp(&b.saturation()))
        .unwrap_or(first);
    let accent_seed = if seed.saturation() < 0.08 {
        first
    } else {
        seed
    };
    let light = base_is_light(base);

    let (bg_main, bg_sidebar, text_seed) = if light {
        (
            mix(accent_seed, WHITE, 0.88),
            mix(accent_seed, WHITE, 0.84),
            mix(accent_seed, BLACK, 0.9),
        )
    } else {
        (
            mix(accent_seed, BLACK, 0.86),
            mix(accent_seed, BLACK, 0.9),
            mix(accent_seed, WHITE, 0.88),
        )
    };
    let text = ensure_contrast(text_seed, bg_main, AA_CONTRAST);
    let secondary = ensure_contrast(mix(text, bg_main, 0.18), bg_main, AA_CONTRAST);
    let muted = ensure_contrast(mix(text, bg_main, 0.34), bg_main, AA_CONTRAST);

    let (card, surface, input, item_active, hover, active) = if light {
        (
            mix(bg_main, WHITE, 0.5),
            mix(bg_main, WHITE, 0.35),
            mix(bg_main, WHITE, 0.5),
            mix(bg_main, text, 0.06),
            mix(bg_main, text, 0.08),
            mix(bg_main, text, 0.12),
        )
    } else {
        (
            mix(bg_main, text, 0.05),
            mix(bg_main, text, 0.08),
            mix(bg_main, text, 0.06),
            mix(bg_main, text, 0.12),
            mix(bg_main, text, 0.1),
            mix(bg_main, text, 0.14),
        )
    };
    let border = mix(bg_main, text, 0.22);
    let border_hover = mix(bg_main, text, 0.38);

    let accent = ensure_contrast(accent_seed, bg_main, UI_CONTRAST);
    let accent_hover = if light {
        mix(accent, BLACK, 0.15)
    } else {
        mix(accent, WHITE, 0.15)
    };
    let accent_text = ensure_contrast(best_on(accent), accent, AA_CONTRAST);
    let accent_rgb = accent.rgb_string();

    set_hex(&mut out, "--bg-main", bg_main);
    set_hex(&mut out, "--bg-sidebar", bg_sidebar);
    set_hex(&mut out, "--bg-card", card);
    set_hex(&mut out, "--bg-surface", surface);
    set_hex(&mut out, "--bg-input", input);
    set_hex(&mut out, "--bg-item-active", item_active);
    set_hex(&mut out, "--surface-dropdown", surface);
    set_hex(&mut out, "--surface-hover", hover);
    set_hex(&mut out, "--surface-active", active);
    set_hex(&mut out, "--toast-bg", input);
    set_hex(&mut out, "--market-hover-bg", hover);
    set_hex(&mut out, "--border-color", border);
    set_hex(&mut out, "--border-hover", border_hover);
    set_hex(&mut out, "--text-primary", text);
    set_hex(&mut out, "--text-secondary", secondary);
    set_hex(&mut out, "--text-muted", muted);
    set_hex(&mut out, "--text-tertiary", muted);
    set_hex(&mut out, "--accent", accent);
    set_hex(&mut out, "--accent-primary", accent);
    set_hex(&mut out, "--accent-hover", accent_hover);
    set_hex(&mut out, "--accent-text", accent_text);
    set_hex(&mut out, "--scrollbar-track", bg_main);
    set_hex(&mut out, "--scrollbar-thumb", border_hover);
    set_hex(&mut out, "--scrollbar-thumb-hover", muted);
    set_str(&mut out, "--accent-rgb", accent_rgb.clone());
    set_str(&mut out, "--bg-card-rgb", card.rgb_string());
    set_str(
        &mut out,
        "--surface-subtle",
        format!("rgba({accent_rgb},0.04)"),
    );
    set_str(
        &mut out,
        "--surface-raised",
        format!("rgba({accent_rgb},0.07)"),
    );
    set_str(
        &mut out,
        "--bg-sidebar-gradient",
        format!(
            "linear-gradient(180deg, {} 0%, {} 100%)",
            bg_sidebar.hex(),
            bg_main.hex()
        ),
    );
    set_str(
        &mut out,
        "--bg-card-gradient",
        format!("linear-gradient(135deg, rgba({accent_rgb},0.08) 0%, rgba({accent_rgb},0) 100%)"),
    );
    set_str(
        &mut out,
        "--shadow-sm",
        format!("0 1px 3px rgba({accent_rgb},0.25)"),
    );
    set_str(
        &mut out,
        "--shadow-md",
        format!("0 4px 12px rgba({accent_rgb},0.30)"),
    );
    set_str(
        &mut out,
        "--shadow-lg",
        format!("0 8px 28px rgba({accent_rgb},0.35)"),
    );
    set_str(
        &mut out,
        "--glow-accent",
        format!("0 0 12px rgba({accent_rgb},0.35)"),
    );
    set_str(
        &mut out,
        "--control-focus-shadow",
        format!("0 0 0 3px rgba({accent_rgb},0.25)"),
    );

    out
}

/// La polaridad la manda el tema base: sus iconos y filtros ya asumen ese
/// esquema y no se derivan de la imagen.
fn base_is_light(base: &HashMap<String, String>) -> bool {
    if let Some(scheme) = base.get("--color-scheme") {
        return scheme.trim().eq_ignore_ascii_case("light");
    }
    base.get("--bg-main")
        .and_then(|value| Rgb::from_hex(value))
        .is_some_and(|color| color.luminance() > 0.5)
}

fn set_hex(out: &mut HashMap<String, String>, key: &str, value: Rgb) {
    if out.get(key).and_then(|old| Rgb::from_hex(old)).is_some() {
        out.insert(key.to_owned(), value.hex());
    }
}

fn set_str(out: &mut HashMap<String, String>, key: &str, value: String) {
    if out.contains_key(key) {
        out.insert(key.to_owned(), value);
    }
}

fn cache_key(bytes: &[u8], light: bool) -> String {
    let digest = Sha256::digest(bytes);
    let mut key = String::with_capacity(41);
    key.push_str("v1-");
    for byte in digest.iter().take(16) {
        let _ = write!(key, "{byte:02x}");
    }
    let _ = write!(key, "-{}", if light { "light" } else { "dark" });
    key
}

fn cache_path(key: &str) -> PathBuf {
    PathManager::get()
        .get_cache_dir()
        .join("wallpaper-theme")
        .join(format!("{key}.json"))
}

fn read_cache(key: &str) -> Option<Vec<Rgb>> {
    let bytes = std::fs::read(cache_path(key)).ok()?;
    let palette: Vec<Rgb> = serde_json::from_slice(&bytes).ok()?;
    (!palette.is_empty()).then_some(palette)
}

fn write_cache(key: &str, palette: &[Rgb]) {
    let path = cache_path(key);
    let Some(dir) = path.parent() else { return };
    if let Err(error) = std::fs::create_dir_all(dir) {
        warn!("No se pudo crear la caché de paletas: {error}");
        return;
    }
    let Ok(bytes) = serde_json::to_vec(palette) else {
        warn!("No se pudo serializar la paleta del fondo");
        return;
    };
    if let Err(error) = atomic_file::write(&path, &bytes) {
        warn!("No se pudo guardar la paleta del fondo: {error}");
    }
}

#[cfg(test)]
#[path = "../tests/services/wallpaper_theme.rs"]
mod tests;
