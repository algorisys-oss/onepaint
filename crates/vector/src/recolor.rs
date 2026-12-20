//! Recolour Artwork (happypaint `engine/vector/recolor-artwork.ts`,
//! v0.246.0; Illustrator's Edit Colors ▸ Recolor Artwork): the selection's
//! colours as a "current → new" list, plus a hue / saturation / lightness
//! shift for all of them.
//!
//! Colours are grouped by their 8-bit value, so a shape and its duplicate
//! are one row even after float round-off. A remap touches fills, strokes,
//! every gradient stop and the appearance stack's paints; opacity is kept.
//! A part that changes colour leaves its global swatch.

use onepaint_stroke::appearance::{all_fills, all_strokes, map_paints};
use onepaint_stroke::bezier::{PathFill, PathSpec, PathStroke};
use std::collections::HashMap;

pub type Rgb = [f32; 3];
/// A colour's 8-bit value: what a row stands for.
pub type ColorKey = [u8; 3];

#[derive(Clone, Debug, PartialEq)]
pub struct ArtColor {
    pub key: ColorKey,
    pub color: Rgb,
    /// Fills, strokes and gradient stops in this colour.
    pub uses: usize,
}

fn byte(v: f32) -> u8 {
    (f64::from(v) * 255.0).round().clamp(0.0, 255.0) as u8
}

pub fn color_key(c: Rgb) -> ColorKey {
    [byte(c[0]), byte(c[1]), byte(c[2])]
}

/// "#rrggbb".
pub fn key_hex(k: ColorKey) -> String {
    format!("#{:02x}{:02x}{:02x}", k[0], k[1], k[2])
}

/// Every colour in `specs`, most used first (ties: darkest first, then by key).
pub fn collect_colors(specs: &[PathSpec]) -> Vec<ArtColor> {
    let mut rows: Vec<ArtColor> = Vec::new();
    let mut at: HashMap<ColorKey, usize> = HashMap::new();
    let mut add = |c: Rgb| {
        let key = color_key(c);
        match at.get(&key) {
            Some(&i) => rows[i].uses += 1,
            None => {
                at.insert(key, rows.len());
                rows.push(ArtColor { key, color: c, uses: 1 });
            }
        }
    };
    for s in specs {
        for f in all_fills(s) {
            match &f.gradient {
                Some(g) => g.stops.iter().for_each(|st| add(st.color)),
                None => add(f.color),
            }
        }
        for st in all_strokes(s) {
            add(st.color);
        }
    }
    let lum = |c: Rgb| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    rows.sort_by(|a, b| b.uses.cmp(&a.uses).then(lum(a.color).total_cmp(&lum(b.color))).then(a.key.cmp(&b.key)));
    rows
}

/// `specs` with each colour whose key is in `map` replaced. Entries that
/// map a colour to its own key are ignored; specs nothing matched are
/// returned unchanged.
pub fn remap_colors(specs: &[PathSpec], map: &HashMap<ColorKey, Rgb>) -> Vec<PathSpec> {
    let real: HashMap<ColorKey, Rgb> = map.iter().filter(|(k, n)| color_key(**n) != **k).map(|(k, n)| (*k, *n)).collect();
    if real.is_empty() {
        return specs.to_vec();
    }
    let to = |c: Rgb| real.get(&color_key(c)).copied();
    let fill = |f: &PathFill| -> PathFill {
        if let Some(g) = &f.gradient {
            let mut hit = false;
            let mut g = g.clone();
            for st in &mut g.stops {
                if let Some(n) = to(st.color) {
                    st.color = n;
                    hit = true;
                }
            }
            if !hit {
                return f.clone();
            }
            let first = g.stops.first().map_or(f.color, |s| s.color);
            return PathFill { color: first, gradient: Some(g), swatch: None, ..f.clone() };
        }
        match to(f.color) {
            Some(n) => PathFill { color: n, swatch: None, ..f.clone() },
            None => f.clone(),
        }
    };
    let stroke = |s: &PathStroke| -> PathStroke {
        match to(s.color) {
            Some(n) => PathStroke { color: n, swatch: None, ..s.clone() },
            None => s.clone(),
        }
    };
    specs.iter().map(|s| map_paints(s, fill, stroke)).collect()
}

/// RGB 0..1 → HSL (h 0..360, s and l 0..1).
pub fn rgb_to_hsl(c: Rgb) -> [f64; 3] {
    let [r, g, b] = c.map(f64::from);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-12 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [(h * 60.0 + 360.0) % 360.0, s.min(1.0), l]
}

/// HSL → RGB 0..1.
pub fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = ((h % 360.0) + 360.0) % 360.0 / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp {
        hp if hp < 1.0 => (c, x, 0.0),
        hp if hp < 2.0 => (x, c, 0.0),
        hp if hp < 3.0 => (0.0, c, x),
        hp if hp < 4.0 => (0.0, x, c),
        hp if hp < 5.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [(r + m) as f32, (g + m) as f32, (b + m) as f32]
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HslShift {
    /// Degrees added to the hue.
    pub hue: f64,
    /// −100..100: −100 is grey, +100 goes all the way to full saturation.
    pub saturation: f64,
    /// −100..100: toward black or white.
    pub lightness: f64,
}

impl HslShift {
    pub fn is_none(&self) -> bool {
        self.hue == 0.0 && self.saturation == 0.0 && self.lightness == 0.0
    }
}

/// One colour shifted. Saturation and lightness move proportionally toward
/// their end (+50 lightness = halfway to white), so a shift never clips and
/// greys stay grey under a hue turn.
pub fn shift_color(c: Rgb, sh: HslShift) -> Rgb {
    if sh.is_none() {
        return c;
    }
    let [h, s, l] = rgb_to_hsl(c);
    let ds = (sh.saturation / 100.0).clamp(-1.0, 1.0);
    let s = if ds < 0.0 { s * (1.0 + ds) } else { s + (1.0 - s) * ds };
    let dl = (sh.lightness / 100.0).clamp(-1.0, 1.0);
    let l = if dl < 0.0 { l * (1.0 + dl) } else { l + (1.0 - l) * dl };
    hsl_to_rgb(h + sh.hue, s, l)
}

/// The colour each row becomes: its own pick if it has one, else its
/// colour, then the shift on top. Rows that stay their own 8-bit value are
/// left out.
pub fn planned_map(rows: &[ArtColor], picked: &HashMap<ColorKey, Rgb>, sh: HslShift) -> HashMap<ColorKey, Rgb> {
    rows.iter()
        .filter_map(|r| {
            let next = shift_color(picked.get(&r.key).copied().unwrap_or(r.color), sh);
            (color_key(next) != r.key).then_some((r.key, next))
        })
        .collect()
}
