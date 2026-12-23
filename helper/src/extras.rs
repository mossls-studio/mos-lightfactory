// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Optical flare extensions merged from `mos_opticalflares` into `mos_lightfactory`:
//! brightest-spot luminance tracking, deterministic temporal flicker, anamorphic streak,
//! chromatic polygonal iris ghosts, and procedural lens dirt texture.

use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceMode {
    ManualPoint = 0,
    BrightestSpot = 1,
}

impl SourceMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::BrightestSpot,
            _ => Self::ManualPoint,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ExtrasParams {
    pub source_mode: SourceMode,
    pub track_threshold: f32, // 0..1
    pub track_focus: f32,     // 0..1
    pub streak_intensity: f32,
    pub streak_length: f32,
    pub streak_angle_rad: f32,
    pub streak_thickness: f32,
    pub iris_intensity: f32,
    pub iris_count: u32,
    pub iris_blades: u32,
    pub iris_rotation_rad: f32,
    pub iris_dispersion: f32, // 0..1
    pub lens_dirt: f32,       // 0..1
    pub dirt_seed: u32,
    pub flicker_amount: f32, // 0..1
    pub flicker_speed: f32,
}

impl Default for ExtrasParams {
    fn default() -> Self {
        Self {
            source_mode: SourceMode::ManualPoint,
            track_threshold: 0.65,
            track_focus: 0.5,
            streak_intensity: 0.0,
            streak_length: 1.0,
            streak_angle_rad: 0.0,
            streak_thickness: 1.0,
            iris_intensity: 0.0,
            iris_count: 8,
            iris_blades: 6,
            iris_rotation_rad: 15.0_f32.to_radians(),
            iris_dispersion: 0.55,
            lens_dirt: 0.0,
            dirt_seed: 42,
            flicker_amount: 0.0,
            flicker_speed: 4.0,
        }
    }
}

#[derive(Clone, Copy)]
struct IrisGhost {
    cx: f32,
    cy: f32,
    bound_sq: f32,
    inv_size: f32,
    intensity: f32,
    color: [f32; 3],
    fill_weight: f32,
    rim_weight: f32,
    softness: f32,
    disp_x: f32,
    disp_y: f32,
    edge_disp: f32,
    cos_rot: f32,
    sin_rot: f32,
    blades: u32,
    half_sector: f32,
    sector: f32,
    inv_cos_half: f32,
}

struct DirtTexture {
    w: usize,
    h: usize,
    data: Vec<f32>,
}

impl DirtTexture {
    fn sample(&self, u: f32, v: f32) -> f32 {
        let cu = u.clamp(0.0, 1.0) * (self.w as f32 - 1.0);
        let cv = v.clamp(0.0, 1.0) * (self.h as f32 - 1.0);
        let x0 = cu.floor() as usize;
        let y0 = cv.floor() as usize;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let fx = cu - x0 as f32;
        let fy = cv - y0 as f32;
        let i00 = self.data[y0 * self.w + x0];
        let i10 = self.data[y0 * self.w + x1];
        let i01 = self.data[y1 * self.w + x0];
        let i11 = self.data[y1 * self.w + x1];
        let top = i00 + (i10 - i00) * fx;
        let bot = i01 + (i11 - i01) * fx;
        top + (bot - top) * fy
    }
}

pub struct ExtrasCtx {
    pub active: bool,
    lx: f32,
    ly: f32,
    origin_x: f32,
    origin_y: f32,
    inv_layer_w: f32,
    inv_layer_h: f32,
    master_gain: f32,
    color: [f32; 3],
    streak_gain: f32,
    st_cos: f32,
    st_sin: f32,
    inv_st_len: f32,
    inv_st_thick_core: f32,
    inv_st_thick_wide: f32,
    st_disp: f32,
    ghosts: Vec<IrisGhost>,
    dirt_gain: f32,
    inv_dirt_r: f32,
    dirt_tex: Option<DirtTexture>,
}

#[inline]
fn sanitize(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[inline]
fn sanitize_nonneg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

#[inline]
fn sanitize_f64(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

#[inline]
fn hash_f32(seed: u32) -> f32 {
    (hash_u32(seed) as f32) * (1.0 / 4_294_967_295.0)
}

fn value_noise_1d(x: f32) -> f32 {
    let i = x.floor() as i32;
    let f = x - i as f32;
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash_f32(i as u32);
    let b = hash_f32(i.wrapping_add(1) as u32);
    a + (b - a) * u
}

fn value_noise_2d(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let h = |gx: i32, gy: i32| -> f32 {
        let k = (gx as u32)
            .wrapping_mul(0x27d4_eb2d)
            .wrapping_add((gy as u32).wrapping_mul(0x1656_67b1))
            .wrapping_add(seed.wrapping_mul(0x9e37_79b9));
        hash_f32(k)
    };
    let n00 = h(ix, iy);
    let n10 = h(ix + 1, iy);
    let n01 = h(ix, iy + 1);
    let n11 = h(ix + 1, iy + 1);
    let top = n00 + (n10 - n00) * ux;
    let bot = n01 + (n11 - n01) * ux;
    top + (bot - top) * uy
}

/// Deterministic temporal flicker returning `(brightness_mult, scale_mult)`.
pub fn flicker_factors(amount: f32, speed: f32, time: f64) -> (f32, f32) {
    let amt = sanitize_nonneg(amount).clamp(0.0, 1.0);
    if amt <= 1e-6 {
        return (1.0, 1.0);
    }
    let spd = sanitize_nonneg(speed).clamp(0.1, 30.0) as f64;
    let t = (sanitize_f64(time) * spd) as f32;
    let w = 0.50 * (t * 2.13).sin()
        + 0.30 * (t * 5.37 + 1.1).sin()
        + 0.20 * (t * 11.71 + 2.4).sin();
    let n = value_noise_1d(t * 3.7 + 7.3) * 2.0 - 1.0;
    let m = (0.62 * w + 0.38 * n).clamp(-1.0, 1.0);
    let bright = (1.0 + amt * 0.60 * m).max(0.05);
    let scale = (1.0 + amt * 0.08 * m).max(0.5);
    (bright, scale)
}

/// Find the brightest hotspot inside the layer extent using luminance-weighted centroid/peak.
pub fn track_brightest_spot(
    buf: &[f32],
    w: usize,
    h: usize,
    origin: [f64; 2],
    layer_size_px: [f64; 2],
    threshold: f32,
    focus: f32,
) -> Option<(f32, f32, f32)> {
    if w == 0 || h == 0 || buf.len() < w * h * 4 {
        return None;
    }
    let x0 = (sanitize_f64(origin[0]).floor() as isize).clamp(0, w as isize) as usize;
    let y0 = (sanitize_f64(origin[1]).floor() as isize).clamp(0, h as isize) as usize;
    let x1 = ((sanitize_f64(origin[0]) + sanitize_f64(layer_size_px[0])).ceil() as isize)
        .clamp(0, w as isize) as usize;
    let y1 = ((sanitize_f64(origin[1]) + sanitize_f64(layer_size_px[1])).ceil() as isize)
        .clamp(0, h as isize) as usize;
    let (sx0, sy0, sx1, sy1) = if x1 > x0 && y1 > y0 {
        (x0, y0, x1, y1)
    } else {
        (0, 0, w, h)
    };

    let thresh = sanitize_nonneg(threshold).clamp(0.0, 1.0);
    let power = 1.0 + sanitize_nonneg(focus).clamp(0.0, 1.0) * 5.0;
    let step = if (sx1 - sx0) > 1280 || (sy1 - sy0) > 960 { 2 } else { 1 };

    let mut sum_w = 0.0_f64;
    let mut sum_x = 0.0_f64;
    let mut sum_y = 0.0_f64;
    let mut max_lum = 0.0_f32;
    let mut peak_x = (sx0 + sx1) as f32 * 0.5;
    let mut peak_y = (sy0 + sy1) as f32 * 0.5;
    let denom = (1.0 - thresh).max(0.05);

    let mut y = sy0;
    while y < sy1 {
        let row = y * w * 4;
        let mut x = sx0;
        while x < sx1 {
            let o = row + x * 4;
            let a = sanitize(buf[o + 3]).clamp(0.0, 1.0);
            if a > 1e-4 {
                let inv_a = 1.0 / a;
                let r = sanitize_nonneg(buf[o]) * inv_a;
                let g = sanitize_nonneg(buf[o + 1]) * inv_a;
                let b = sanitize_nonneg(buf[o + 2]) * inv_a;
                let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                if lum > max_lum {
                    max_lum = lum;
                    peak_x = x as f32 + 0.5;
                    peak_y = y as f32 + 0.5;
                }
                if lum > thresh {
                    let norm = ((lum - thresh) / denom).min(8.0);
                    let weight = (norm.powf(power) * a) as f64;
                    sum_w += weight;
                    sum_x += weight * (x as f64 + 0.5);
                    sum_y += weight * (y as f64 + 0.5);
                }
            }
            x += step;
        }
        y += step;
    }

    if max_lum <= thresh || sum_w <= 1e-9 {
        return None;
    }
    let trigger_gain = ((max_lum - thresh) / 0.12).clamp(0.0, 1.0);
    let cx = (sum_x / sum_w) as f32;
    let cy = (sum_y / sum_w) as f32;
    let peak_blend = sanitize_nonneg(focus).clamp(0.0, 1.0).powi(2) * 0.45;
    let fx = cx + (peak_x - cx) * peak_blend;
    let fy = cy + (peak_y - cy) * peak_blend;
    Some((fx, fy, trigger_gain))
}

fn ghost_tint(base: [f32; 3], idx: u32, seed: u32) -> [f32; 3] {
    const COATINGS: [[f32; 3]; 7] = [
        [1.00, 0.88, 0.68],
        [0.45, 0.95, 0.78],
        [0.52, 0.78, 1.15],
        [1.08, 0.56, 0.86],
        [0.72, 1.02, 0.62],
        [1.12, 0.74, 0.48],
        [0.64, 0.90, 1.05],
    ];
    let c = COATINGS[(hash_u32(idx.wrapping_mul(31).wrapping_add(seed)) as usize) % COATINGS.len()];
    let mix_amt = 0.35 + 0.35 * hash_f32(idx.wrapping_mul(97).wrapping_add(13));
    [
        base[0] * (1.0 - mix_amt) + base[0].max(0.25) * c[0] * mix_amt,
        base[1] * (1.0 - mix_amt) + base[1].max(0.25) * c[1] * mix_amt,
        base[2] * (1.0 - mix_amt) + base[2].max(0.25) * c[2] * mix_amt,
    ]
}

fn build_iris_ghosts(
    lx: f32,
    ly: f32,
    cx: f32,
    cy: f32,
    base_r: f32,
    global_rot_rad: f32,
    color: [f32; 3],
    ex: &ExtrasParams,
) -> Vec<IrisGhost> {
    let count = ex.iris_count.min(16);
    if count == 0 || ex.iris_intensity <= 1e-6 {
        return Vec::new();
    }
    let ax = cx - lx;
    let ay = cy - ly;
    let axis_len = ax.hypot(ay);
    let (ax_u, ay_u) = if axis_len > 1e-3 {
        (ax / axis_len, ay / axis_len)
    } else {
        (1.0, 0.0)
    };
    let blades = if ex.iris_blades >= 3 { ex.iris_blades.min(12) } else { 0 };
    let half_sector = if blades >= 3 { PI / blades as f32 } else { PI };
    let sector = half_sector * 2.0;
    let inv_cos_half = if blades >= 3 {
        1.0 / half_sector.cos().max(0.25)
    } else {
        1.0
    };
    let rot_base = global_rot_rad + ex.iris_rotation_rad;
    let disp_param = sanitize_nonneg(ex.iris_dispersion).clamp(0.0, 1.0);

    const AXIS_SLOTS: [f32; 16] = [
        -0.30, 0.34, 0.56, 0.78, 1.06, 1.28, 1.52, 1.78, 0.19, 0.66, 0.92, 1.18, 1.40, 1.66, 1.94,
        2.16,
    ];
    const SIZE_SLOTS: [f32; 16] = [
        0.085, 0.048, 0.135, 0.068, 0.105, 0.165, 0.060, 0.125, 0.036, 0.088, 0.052, 0.142, 0.072,
        0.095, 0.190, 0.078,
    ];
    const INTENSITY_SLOTS: [f32; 16] = [
        0.34, 0.55, 0.22, 0.48, 0.30, 0.20, 0.58, 0.32, 0.62, 0.26, 0.46, 0.24, 0.42, 0.36, 0.18,
        0.40,
    ];

    let mut ghosts = Vec::with_capacity(count as usize);
    let gain = sanitize_nonneg(ex.iris_intensity);
    for i in 0..count {
        let iu = i as usize;
        let j1 = hash_f32(i.wrapping_mul(17).wrapping_add(101)) - 0.5;
        let j2 = hash_f32(i.wrapping_mul(53).wrapping_add(211)) - 0.5;
        let j3 = hash_f32(i.wrapping_mul(89).wrapping_add(307));

        let t = AXIS_SLOTS[iu] + j1 * 0.09;
        let gcx = lx + ax * t;
        let gcy = ly + ay * t;
        let size = (base_r * SIZE_SLOTS[iu] * (1.0 + j2 * 0.22)).max(2.0);
        let style_ring = j3 > 0.62;
        let fill_weight = if style_ring { 0.22 } else { 0.56 };
        let rim_weight = if style_ring { 0.62 } else { 0.28 };
        let softness = if j3 > 0.78 {
            0.24
        } else if style_ring {
            0.13
        } else {
            0.18
        };
        let rot = rot_base + j1 * 0.08;
        let disp_mag = disp_param * size * (0.025 + 0.055 * t.abs().min(1.5));
        let edge_disp = disp_param * 0.038;
        let max_bound = size * inv_cos_half * (1.0 + softness * 1.6 + edge_disp) + disp_mag + 2.0;

        ghosts.push(IrisGhost {
            cx: gcx,
            cy: gcy,
            bound_sq: max_bound * max_bound,
            inv_size: 1.0 / size,
            intensity: INTENSITY_SLOTS[iu] * (0.85 + 0.30 * j3) * gain,
            color: ghost_tint(color, i, 7),
            fill_weight,
            rim_weight,
            softness,
            disp_x: ax_u * disp_mag,
            disp_y: ay_u * disp_mag,
            edge_disp,
            cos_rot: rot.cos(),
            sin_rot: rot.sin(),
            blades,
            half_sector,
            sector,
            inv_cos_half,
        });
    }
    ghosts
}

fn build_dirt_texture(aspect: f32, seed: u32) -> DirtTexture {
    let w = 256usize;
    let h = ((w as f32 / aspect.clamp(0.4, 3.5)).round() as usize).clamp(96, 256);
    let mut data = vec![0.0_f32; w * h];
    let inv_w = 1.0 / w as f32;
    let inv_h = 1.0 / h as f32;
    let asp = aspect.clamp(0.5, 2.0);
    for y in 0..h {
        let v = y as f32 * inv_h;
        for x in 0..w {
            let u = x as f32 * inv_w;
            let n1 = value_noise_2d(u * 3.8, v * 3.8 * asp, seed.wrapping_add(11));
            let n2 = value_noise_2d(u * 8.6 + 3.1, v * 8.6 * asp + 1.7, seed.wrapping_add(29));
            let n3 = value_noise_2d(u * 19.0 - 2.3, v * 19.0 * asp + 4.9, seed.wrapping_add(53));
            let fbm = 0.52 * n1 + 0.31 * n2 + 0.17 * n3;
            data[y * w + x] = (fbm - 0.44).max(0.0) * 0.72;
        }
    }
    for i in 0..78u32 {
        let base = seed.wrapping_mul(1009).wrapping_add(i.wrapping_mul(37));
        let sx = hash_f32(base.wrapping_add(1)) * w as f32;
        let sy = hash_f32(base.wrapping_add(2)) * h as f32;
        let r_sel = hash_f32(base.wrapping_add(3));
        let rad = if r_sel < 0.52 {
            1.8 + hash_f32(base.wrapping_add(4)) * 3.6
        } else if r_sel < 0.86 {
            4.8 + hash_f32(base.wrapping_add(4)) * 7.8
        } else {
            11.0 + hash_f32(base.wrapping_add(4)) * 12.0
        };
        let bright = (0.20 + 0.65 * hash_f32(base.wrapping_add(5)))
            * (if r_sel > 0.86 { 0.55 } else { 0.85 });
        let is_ring = hash_f32(base.wrapping_add(6)) > 0.68;

        let bx0 = (sx - rad - 3.0).floor().max(0.0) as usize;
        let bx1 = ((sx + rad + 3.0).ceil() as usize).min(w);
        let by0 = (sy - rad - 3.0).floor().max(0.0) as usize;
        let by1 = ((sy + rad + 3.0).ceil() as usize).min(h);
        let inv_r = 1.0 / rad.max(0.5);

        for y in by0..by1 {
            let dy = y as f32 + 0.5 - sy;
            let row = y * w;
            for x in bx0..bx1 {
                let dx = x as f32 + 0.5 - sx;
                let d = (dx * dx + dy * dy).sqrt() * inv_r;
                if d < 1.32 {
                    let val = if is_ring {
                        let disc = smoothstep(1.20, 0.45, d) * 0.34;
                        let rim = (-((d - 0.82) / 0.28).powi(2)).exp() * 0.48;
                        (disc + rim) * bright
                    } else {
                        let g = (-d * d * 2.1).exp() * 0.42;
                        let flat = smoothstep(1.18, 0.38, d) * 0.40;
                        (g + flat) * bright
                    };
                    data[row + x] = (data[row + x] + val * 0.58).min(1.6);
                }
            }
        }
    }
    for i in 0..56u32 {
        let base = seed.wrapping_mul(2027).wrapping_add(i.wrapping_mul(59));
        let sx = (hash_f32(base.wrapping_add(1)) * (w as f32 - 3.0)) as usize + 1;
        let sy = (hash_f32(base.wrapping_add(2)) * (h as f32 - 3.0)) as usize + 1;
        let val = 0.25 + 0.55 * hash_f32(base.wrapping_add(3));
        for oy in -1i32..=1 {
            for ox in -1i32..=1 {
                let wt = if ox == 0 && oy == 0 {
                    0.70
                } else if ox == 0 || oy == 0 {
                    0.26
                } else {
                    0.12
                };
                let idx = ((sy as i32 + oy) as usize) * w + ((sx as i32 + ox) as usize);
                data[idx] = (data[idx] + val * wt).min(1.8);
            }
        }
    }
    DirtTexture { w, h, data }
}

pub fn prepare(
    lx: f32,
    ly: f32,
    origin: [f32; 2],
    layer_w: f32,
    layer_h: f32,
    base_r: f32,
    master_gain: f32,
    global_rot_rad: f32,
    color: [f32; 3],
    ex: &ExtrasParams,
) -> ExtrasCtx {
    let streak_gain = sanitize_nonneg(ex.streak_intensity);
    let dirt_gain = sanitize_nonneg(ex.lens_dirt).clamp(0.0, 1.0);
    let ghosts = build_iris_ghosts(lx, ly, origin[0] + layer_w * 0.5, origin[1] + layer_h * 0.5, base_r, global_rot_rad, color, ex);
    let active = master_gain > 1e-6 && (streak_gain > 1e-6 || !ghosts.is_empty() || dirt_gain > 1e-6);

    let st_angle = sanitize(global_rot_rad + ex.streak_angle_rad);
    let st_len = (base_r * 0.72 * sanitize_nonneg(ex.streak_length).clamp(0.05, 5.0)).max(2.0);
    let st_thick = sanitize_nonneg(ex.streak_thickness).clamp(0.1, 5.0);
    let st_thick_core = (base_r * 0.011 * st_thick).max(0.8);
    let st_thick_wide = (base_r * 0.044 * st_thick).max(2.5);
    let disp = sanitize_nonneg(ex.iris_dispersion).clamp(0.0, 1.0);

    let dirt_tex = if active && dirt_gain > 1e-6 {
        let aspect = (layer_w / layer_h.max(1.0)).max(0.4);
        Some(build_dirt_texture(aspect, ex.dirt_seed))
    } else {
        None
    };

    ExtrasCtx {
        active,
        lx,
        ly,
        origin_x: origin[0],
        origin_y: origin[1],
        inv_layer_w: 1.0 / layer_w.max(1.0),
        inv_layer_h: 1.0 / layer_h.max(1.0),
        master_gain,
        color,
        streak_gain,
        st_cos: st_angle.cos(),
        st_sin: st_angle.sin(),
        inv_st_len: 1.0 / st_len,
        inv_st_thick_core: 1.0 / st_thick_core,
        inv_st_thick_wide: 1.0 / st_thick_wide,
        st_disp: 0.14 * disp,
        ghosts,
        dirt_gain,
        inv_dirt_r: 1.0 / (base_r * 0.78).max(4.0),
        dirt_tex,
    }
}

#[inline]
fn eval_ghost_channel(g: &IrisGhost, dx: f32, dy: f32, inv_size: f32) -> f32 {
    let r = (dx * dx + dy * dy).sqrt();
    let d = if g.blades < 3 {
        r * inv_size
    } else {
        let rx = dx * g.cos_rot - dy * g.sin_rot;
        let ry = dx * g.sin_rot + dy * g.cos_rot;
        let a = ((ry.atan2(rx) + g.half_sector).rem_euclid(g.sector)) - g.half_sector;
        let poly_d = r * a.cos() * inv_size;
        poly_d * 0.94 + (r * inv_size / g.inv_cos_half) * 0.06
    };
    let soft = g.softness;
    if d > 1.0 + soft * 1.4 {
        return 0.0;
    }
    let fill = smoothstep(1.0 + soft, 1.0 - soft, d);
    let rim_w = 0.055 + soft * 0.55;
    let rim = (-((d - 0.92) / rim_w).powi(2)).exp();
    let inner_grad = 0.40 + 0.60 * d.clamp(0.0, 1.0).powi(2);
    (fill * inner_grad * g.fill_weight + rim * g.rim_weight) * g.intensity
}

#[inline]
pub fn eval(ctx: &ExtrasCtx, px: f32, py: f32) -> (f32, f32, f32) {
    if !ctx.active {
        return (0.0, 0.0, 0.0);
    }
    let dx = px - ctx.lx;
    let dy = py - ctx.ly;
    let mut fr = 0.0_f32;
    let mut fg = 0.0_f32;
    let mut fb = 0.0_f32;

    if ctx.streak_gain > 1e-6 {
        let u = dx * ctx.st_cos + dy * ctx.st_sin;
        let v = -dx * ctx.st_sin + dy * ctx.st_cos;
        let across_w = v * ctx.inv_st_thick_wide;
        if across_w.abs() < 4.5 {
            let along = u * ctx.inv_st_len;
            if along.abs() < 4.2 {
                let across_c = v * ctx.inv_st_thick_core;
                let a2 = along * along;
                let al_r = along * (1.0 - ctx.st_disp);
                let al_b = along * (1.0 + ctx.st_disp);
                let core_env = (-across_c * across_c * 1.8).exp();
                let wide_env = (-across_w * across_w).exp();

                let decay_r = (1.0 / (1.0 + al_r * al_r * 2.5)) * (-al_r.abs() * 1.05).exp();
                let decay_g = (1.0 / (1.0 + a2 * 2.6)) * (-along.abs() * 1.12).exp();
                let decay_b = (1.0 / (1.0 + al_b * al_b * 2.8)) * (-al_b.abs() * 1.18).exp();

                let w_env = (1.0 / (1.0 + a2 * 1.35)) * wide_env * 0.44;
                let sr = (decay_r * core_env * 1.15 + w_env) * ctx.streak_gain;
                let sg = (decay_g * core_env * 1.15 + w_env) * ctx.streak_gain;
                let sb = (decay_b * core_env * 1.15 + w_env * 1.15) * ctx.streak_gain;

                let hot_s = (-(a2 * 4.5 + across_c * across_c * 1.2)).exp() * 0.48 * ctx.streak_gain;
                fr += sr * (0.28 + 0.72 * ctx.color[0]) + hot_s;
                fg += sg * (0.42 + 0.58 * ctx.color[1]) + hot_s;
                fb += sb * (0.58 + 0.42 * ctx.color[2]) + hot_s;
            }
        }
    }

    for g in &ctx.ghosts {
        let gx = px - g.cx;
        let gy = py - g.cy;
        if gx * gx + gy * gy > g.bound_sq {
            continue;
        }
        let gr = eval_ghost_channel(g, gx - g.disp_x, gy - g.disp_y, g.inv_size / (1.0 + g.edge_disp));
        let gg = eval_ghost_channel(g, gx, gy, g.inv_size);
        let gb = eval_ghost_channel(g, gx + g.disp_x, gy + g.disp_y, g.inv_size / (1.0 - g.edge_disp).max(0.5));
        fr += gr * g.color[0];
        fg += gg * g.color[1];
        fb += gb * g.color[2];
    }

    if ctx.dirt_gain > 1e-6 {
        if let Some(ref tex) = ctx.dirt_tex {
            let dist = (dx * dx + dy * dy).sqrt();
            let dd = dist * ctx.inv_dirt_r;
            if dd < 2.8 {
                let u = (px - ctx.origin_x) * ctx.inv_layer_w;
                let v = (py - ctx.origin_y) * ctx.inv_layer_h;
                let tex_v = tex.sample(u, v);
                if tex_v > 1e-4 {
                    let illum = (-dd * dd * 1.65).exp() + 0.12 * (-dd * 0.95).exp();
                    let dv = tex_v * illum * ctx.dirt_gain * 0.62;
                    fr += dv * (0.35 + 0.65 * ctx.color[0]);
                    fg += dv * (0.35 + 0.65 * ctx.color[1]);
                    fb += dv * (0.35 + 0.65 * ctx.color[2]);
                }
            }
        }
    }

    let mg = ctx.master_gain;
    (
        sanitize_nonneg(fr * mg),
        sanitize_nonneg(fg * mg),
        sanitize_nonneg(fb * mg),
    )
}
