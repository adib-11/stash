//! Coarse, local hints from the thumbnail. The high nibble is page geometry,
//! the low nibble is a guess about a prominent line of type. Zero means unknown.
const SIDEBAR: u8 = 0x10;
const SPLIT: u8 = 0x20;
const GRID: u8 = 0x30;
const HERO: u8 = 0x40;
const SERIF: u8 = 1;
const SANS: u8 = 2;
const MONO: u8 = 3;
const SCRIPT: u8 = 4;
const HEAVY: u8 = 5;

pub fn evidence(style: u8, word: &str) -> Option<&'static str> {
    match (style & 0xf0, style & 15, word) {
        (SIDEBAR, _, "sidebar" | "sidenav") => Some("narrow side panel"),
        (SPLIT, _, "split" | "columns") => Some("split columns"),
        (GRID, _, "grid" | "tiles" | "tiled") => Some("repeated columns"),
        (HERO, _, "hero" | "centered" | "centred") => Some("centered heading"),
        (_, HEAVY, "heavy" | "bold") => Some("heavy strokes"),
        (_, MONO, "mono" | "monospace" | "monospaced") => Some("even letter spacing"),
        (_, SCRIPT, "script" | "cursive" | "handwritten") => Some("slanted strokes"),
        (_, SERIF, "serif") => Some("serif-like letter feet"),
        (_, SANS, "sans") => Some("sans-serif-like strokes"),
        _ => None,
    }
}

pub fn hints(image: &image::RgbImage) -> u8 {
    let (w, h) = (image.width() as usize, image.height() as usize);
    if w < 96 || h < 64 {
        return 0;
    }
    let gray: Vec<u8> = image
        .pixels()
        .map(|p| {
            let [r, g, b] = p.0.map(u16::from);
            ((r * 3 + g * 6 + b) / 10) as u8
        })
        .collect();
    // Long vertical borders survive JPEG blur. Group nearby edges of the same rule.
    let mut edges = vec![0; w];
    for row in gray.chunks_exact(w) {
        for (i, pair) in row.windows(4).enumerate() {
            if pair[0].abs_diff(pair[3]) > 16 {
                edges[i + 1] += 1;
            }
        }
    }
    let mut cols = Vec::new();
    for (i, n) in edges.into_iter().enumerate() {
        if n * 5 > h * 2 && cols.last().is_none_or(|&last| i > last + 5) {
            cols.push(i);
        }
    }
    let (mut layout, left, right) = match cols.as_slice() {
        [x] if *x < w / 10 || *x > 9 * w / 10 => (0, 0, w),
        [x] if *x < 2 * w / 5 => (SIDEBAR, x + 4, w),
        [x] if *x > 3 * w / 5 => (SIDEBAR, 0, x - 4),
        [x] => (SPLIT, 0, x - 4),
        _ if (3..=12).contains(&cols.len()) => (GRID, 0, w),
        _ => (0, 0, w),
    };
    let rows: Vec<_> = gray.chunks_exact(w).map(|row| &row[left..right]).collect();
    let Some((start, end)) = heading(&rows) else {
        return layout;
    };
    let mut profile = vec![0; right - left];
    let mut widths = Vec::new();
    let mut runs = 0;
    for row in &rows[start..end] {
        let background = background(row);
        let mut prev = false;
        let mut width = 0;
        for (x, &v) in row.iter().enumerate() {
            let ink = v.abs_diff(background) > 65;
            if ink {
                width += 1;
                profile[x] += 1;
                if !prev {
                    runs += 1;
                }
            }
            prev = ink;
        }
        widths.push(width);
    }
    if cols.is_empty() && start > h / 10 && end < h * 3 / 4 {
        let l = profile.iter().take_while(|&&n| n < 2).count();
        let r = profile.iter().rev().take_while(|&&n| n < 2).count();
        if l.min(r) > w / 12 && l.abs_diff(r) < w / 10 {
            layout = HERO;
        }
    }
    layout | lettering(&profile, &mut widths, runs)
}

fn background(row: &[u8]) -> u8 {
    let mut bins = [0; 16];
    for &pixel in row {
        bins[(pixel / 16) as usize] += 1;
    }
    (0..16).max_by_key(|i| bins[*i]).unwrap() as u8 * 16 + 8
}

// Text alternates between foreground and background many times along a line.
// Look for a prominent band with quiet margins above and below.
fn heading(rows: &[&[u8]]) -> Option<(usize, usize)> {
    let mut start = 0;
    let mut best = 0;
    let mut found = None;
    for (i, row) in rows.iter().enumerate() {
        let bg = background(row);
        let mut prev = false;
        let mut transitions = 0;
        let mut ink = 0;
        for &v in *row {
            let active = v.abs_diff(bg) > 65;
            transitions += usize::from(active != prev);
            ink += usize::from(active);
            prev = active;
        }
        if transitions >= 8 && ink * 10 < row.len() * 7 {
            continue;
        }
        let size = i - start;
        if size > best && (14..=rows.len() / 4).contains(&size) {
            found = Some((start, i));
            best = size;
        }
        start = i + 1;
    }
    found
}

// These are hints about a line, never a font identification. Estimate weight
// from stroke width, slant from the absence of vertical stems, and serifs
// from a wider baseline. Reject sparse or photographic regions.
fn lettering(profile: &[usize], widths: &mut [usize], runs: usize) -> u8 {
    let height = widths.len();
    let ink = widths.iter().sum::<usize>();
    let occupied = profile.iter().filter(|&&v| v >= 2).count();
    if occupied < height * 2 || runs == 0 || ink * 8 < height * occupied {
        return 0;
    }
    let stroke = ink as f32 / (runs * height) as f32;
    if !(0.07..0.45).contains(&stroke) {
        return 0;
    }
    if stroke > 0.27 {
        return HEAVY;
    }
    if profile.iter().all(|&n| n * 4 < height * 3) && stroke < 0.16 {
        return SCRIPT;
    }

    // Centers of adjacent glyphs are regularly spaced in monospaced text.
    let mut centers = vec![];
    let mut start = 0;
    for (i, &value) in profile.iter().enumerate() {
        if value < 2 {
            if i >= start + 2 {
                centers.push(start + i);
            }
            start = i + 1;
        }
    }
    if centers.len() < 5 {
        return 0;
    }
    let mut gaps: Vec<_> = centers.windows(2).map(|pair| pair[1] - pair[0]).collect();
    gaps.sort_unstable();
    let typical = gaps[gaps.len() / 2];
    gaps.retain(|&n| n * 10 <= typical * 14);
    let mean = gaps.iter().sum::<usize>() as f32 / gaps.len() as f32;
    let variance = gaps.iter().map(|&n| (n as f32 - mean).powi(2)).sum::<f32>() / gaps.len() as f32;
    if variance.sqrt() < mean * 0.09 {
        return MONO;
    }
    let peak = *widths.iter().max().unwrap();
    let base = widths.iter().rposition(|&n| n * 10 > peak * 4).unwrap();
    let feet = widths[base.saturating_sub(1)];
    widths.sort_unstable();
    if feet * 10 > widths[height / 2] * 14 {
        SERIF
    } else {
        SANS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn long_borders_and_centered_headings() {
        let sample = |ink: &dyn Fn(u32, u32) -> bool| {
            hints(&RgbImage::from_fn(320, 200, |x, y| {
                Rgb([if ink(x, y) { 30 } else { 220 }; 3])
            }))
        };
        assert_eq!(sample(&|_, _| false), 0);
        assert_eq!(sample(&|x, _| x < 80), SIDEBAR);
        assert_eq!(sample(&|x, _| x > 240), SIDEBAR);
        assert_eq!(sample(&|x, _| x < 160), SPLIT);
        assert_eq!(sample(&|x, y| x % 100 < 90 && y % 100 < 90), GRID);
        let text = sample(&|x, y| (80..240).contains(&x) && (70..90).contains(&y) && x % 10 < 4);
        assert_eq!(text, HERO | MONO);
        assert!(evidence(text, "mono").is_some());
        assert!(evidence(text, "serif").is_none());
        assert_eq!(
            sample(&|x, y| (80..240).contains(&x) && (70..90).contains(&y) && x % 12 < 8),
            HERO | HEAVY
        );
    }
}
