// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Pure-Rust multi-element optical lens flare rendering engine (`mos_lightfactory`).
//!
//! Zero protocol, JSON, I/O, or localization dependencies so this module can be moved
//! cleanly into standalone Rust crates or future EffectCraft native plug-ins.

use crate::extras::{self, ExtrasCtx, ExtrasParams, SourceMode};
use crate::presets::{self, GhostElem, GhostShape, PresetDef};
use std::f32::consts::{PI, TAU};
use std::thread;

/// Output compositing mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    /// Additive flare over original layer with unmult-safe union alpha.
    Composite = 0,
    /// Isolated flare with premultiplied unmult alpha derived from luminance.
    Transparent = 1,
    /// Isolated flare over solid opaque black backdrop (`alpha = 1.0`).
    Black = 2,
}

impl RenderMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Transparent,
            2 => Self::Black,
            _ => Self::Composite,
        }
    }
}

/// Typed render parameters for `mos.lightfactory`.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Preset index (0..5).
    pub preset: u32,
    /// Light source position in **buffer pixels** (layer `(0, 0)` is at `origin`).
    pub position: [f32; 2],
    /// Global flare brightness in percent (`100.0` = nominal).
    pub brightness: f32,
    /// Global flare size scale in percent (`100.0` = nominal).
    pub scale: f32,
    /// Global rotation angle in degrees.
    pub angle_deg: f32,
    /// Global tint color (RGB 0..1+; alpha unused). White `[1,1,1]` leaves preset hues intact.
    pub color: [f32; 3],
    /// Star spike intensity multiplier in percent (`0` = off, `100` = preset default).
    pub star_spikes: f32,
    /// Optional spike count override (`0` = preset default, `1..=24` = forced ray count).
    pub spike_count: u32,
    /// Rainbow prism chroma fan intensity in percent (`0` = off, `100` = preset default).
    pub chroma_fan_intensity: f32,
    /// Spectral diffraction ring halo intensity in percent (`0` = off, `100` = preset default).
    pub ring_halo_intensity: f32,
    /// Lens ghost chain intensity in percent (`0` = off, `100` = preset default).
    pub ghost_intensity: f32,
    /// Chromatic RGB dispersion spread multiplier in percent (`100` = preset default).
    pub chromatic_spread: f32,
    /// Realistic lens hood/frame-edge obscuration fade in percent (`0` = off, `100` = full fade).
    pub edge_fade: f32,
    /// Output compositing mode.
    pub render_mode: RenderMode,
    /// Overall wet/dry mix in percent (`0.0` = bit-exact identity).
    pub mix: f32,
    /// Merged optical-flares extensions (tracking, streak, polygonal iris, lens dirt, flicker).
    pub extras: ExtrasParams,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            preset: 0,
            position: [0.0, 0.0],
            brightness: 100.0,
            scale: 100.0,
            angle_deg: 0.0,
            color: [1.0, 1.0, 1.0],
            star_spikes: 100.0,
            spike_count: 0,
            chroma_fan_intensity: 100.0,
            ring_halo_intensity: 100.0,
            ghost_intensity: 100.0,
            chromatic_spread: 100.0,
            edge_fade: 80.0,
            render_mode: RenderMode::Composite,
            mix: 100.0,
            extras: ExtrasParams::default(),
        }
    }
}

/// Compute subtle canvas padding (in buffer pixels per side) to allow optical flare bleed
/// outside layer bounds. Capped sensibly to avoid excessive allocation.
pub fn padding(params: &Params, view_scale: f64) -> u32 {
    if !view_scale.is_finite() || view_scale <= 0.0 {
        return 0;
    }
    let mix = sanitize_nonneg(params.mix);
    let bright = sanitize_nonneg(params.brightness);
    if mix <= 1e-6 || bright <= 1e-6 {
        return 0;
    }
    let flare_scale = (sanitize_nonneg(params.scale) / 100.0).clamp(0.1, 2.5);
    let raw = 48.0 * flare_scale as f64 * view_scale;
    raw.round().clamp(0.0, 160.0) as u32
}

/// Precomputed per-frame optical geometry for a single ghost element (with cull bbox).
#[derive(Clone, Copy)]
struct PreparedGhost {
    elem: GhostElem,
    cx_r: f32,
    cy_r: f32,
    cx_g: f32,
    cy_g: f32,
    cx_b: f32,
    cy_b: f32,
    rad_r: f32,
    rad_g: f32,
    rad_b: f32,
    cos_rot: f32,
    sin_rot: f32,
    gain_r: f32,
    gain_g: f32,
    gain_b: f32,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

/// Precomputed per-frame scene constants shared across all worker threads.
struct FrameCtx<'a> {
    preset: &'a PresetDef,
    w: usize,
    lx: f32,
    ly: f32,
    ref_dim: f32,
    r_scaled: f32,
    rot_rad: f32,
    // Unit axis from lens center to light source (fallback to rotated X axis when centered).
    axis_angle: f32,
    // Glow params in pixels
    core_r: f32,
    inner_r: f32,
    outer_r: f32,
    // Spike params in pixels
    spike_gain: f32,
    spike_n: f32,
    spike_len: f32,
    spike_w: f32,
    spike_rot: f32,
    sec_spike_n: f32,
    sec_spike_len: f32,
    sec_spike_w: f32,
    sec_spike_rot: f32,
    micro_rays_gain: f32,
    micro_r: f32,
    // Streak params
    streak1_gain: f32,
    streak1_len: f32,
    streak1_thk: f32,
    streak1_cos: f32,
    streak1_sin: f32,
    streak2_gain: f32,
    streak2_len: f32,
    streak2_thk: f32,
    streak2_cos: f32,
    streak2_sin: f32,
    // Chroma fan params
    fan_gain: f32,
    fan_r: f32,
    fan_w: f32,
    fan_angle: f32,
    // Ring halo params
    ring_gain: f32,
    ring_r: f32,
    ring_w: f32,
    ring_disp: f32,
    ring_sec_r: f32,
    ring_sec_w: f32,
    ring_sec_gain: f32,
    ring_cos: f32,
    ring_sin: f32,
    // Global scales & tint
    primary_gain: f32,
    tint_r: f32,
    tint_g: f32,
    tint_b: f32,
    chroma_mul: f32,
    mix: f32,
    mode: RenderMode,
    ghosts: Vec<PreparedGhost>,
    extras: ExtrasCtx,
}

#[inline]
fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[inline]
fn sanitize_nonneg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        0.0
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-8 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn gaussian(x: f32, mu: f32, sigma: f32) -> f32 {
    let d = (x - mu) / sigma;
    (-d * d).exp()
}

/// Smooth visible-spectrum RGB approximation for `t in [0, 1]` (violet -> blue -> cyan -> green -> amber -> red).
#[inline]
fn spectral_rgb(t: f32) -> [f32; 3] {
    let tc = t.clamp(0.0, 1.0);
    let r = gaussian(tc, 0.78, 0.19) + 0.34 * gaussian(tc, 0.06, 0.09);
    let g = gaussian(tc, 0.48, 0.17);
    let b = gaussian(tc, 0.20, 0.16);
    [r, g, b]
}

/// Wrap angle difference into `[-PI, PI]`.
#[inline]
fn wrap_angle_diff(a: f32, b: f32) -> f32 {
    let mut d = (a - b) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

/// Compute realistic barrel/frame-edge obscuration visibility in `[0, 1]`.
/// `1.0` when well inside `[x0, x1] x [y0, y1]`, fading smoothly across edges and reaching `0.0` outside.
fn compute_edge_visibility(lx: f32, ly: f32, origin: [f32; 2], layer_w: f32, layer_h: f32) -> f32 {
    let x0 = origin[0];
    let y0 = origin[1];
    let x1 = x0 + layer_w;
    let y1 = y0 + layer_h;
    let min_dim = layer_w.min(layer_h).max(1.0);
    let inner_margin = 0.06 * min_dim;
    let outer_margin = 0.10 * min_dim;

    let dx_in = (lx - x0).min(x1 - lx);
    let dy_in = (ly - y0).min(y1 - ly);
    let vx = smoothstep(-outer_margin, inner_margin, dx_in);
    let vy = smoothstep(-outer_margin, inner_margin, dy_in);
    vx * vy
}

fn prepare_ctx<'a>(
    w: usize,
    h: usize,
    origin: [f64; 2],
    layer_size: [f64; 2],
    view_scale: f64,
    params: &Params,
    resolved_pos: [f32; 2],
    trigger_gain: f32,
    flicker_b: f32,
    flicker_s: f32,
) -> FrameCtx<'a> {
    let preset = presets::get_preset(params.preset);
    let vs = if view_scale.is_finite() && view_scale > 0.0 {
        view_scale as f32
    } else {
        1.0
    };
    let ox = if origin[0].is_finite() {
        origin[0] as f32
    } else {
        0.0
    };
    let oy = if origin[1].is_finite() {
        origin[1] as f32
    } else {
        0.0
    };
    let lw = if layer_size[0].is_finite() && layer_size[0] > 0.0 {
        layer_size[0] as f32 * vs
    } else {
        w as f32
    };
    let lh = if layer_size[1].is_finite() && layer_size[1] > 0.0 {
        layer_size[1] as f32 * vs
    } else {
        h as f32
    };

    let lx = sanitize(resolved_pos[0]);
    let ly = sanitize(resolved_pos[1]);
    let cx = ox + 0.5 * lw;
    let cy = oy + 0.5 * lh;
    let vx = lx - cx;
    let vy = ly - cy;
    let v_len = (vx * vx + vy * vy).sqrt();

    let rot_rad = sanitize(params.angle_deg).to_radians();
    let axis_angle = if v_len > 1e-3 {
        vy.atan2(vx)
    } else {
        rot_rad
    };
    // Vector pointing from light source toward lens center (where optical reflections/fan point).
    let to_center_angle = axis_angle + PI;

    let ref_dim = 0.5 * (lw * lw + lh * lh).sqrt().max(1.0);
    let flare_scale = (sanitize_nonneg(params.scale) / 100.0).clamp(0.05, 5.0) * flicker_s;
    let r_scaled = ref_dim * flare_scale;

    let bright = (sanitize_nonneg(params.brightness) / 100.0) * trigger_gain * flicker_b;
    let fade_strength = (sanitize_nonneg(params.edge_fade) / 100.0).clamp(0.0, 1.0);
    let vis = compute_edge_visibility(lx, ly, [ox, oy], lw, lh);
    let primary_fade = 1.0 + (vis - 1.0) * fade_strength;
    let secondary_fade = 1.0 + (vis.powf(1.4) - 1.0) * fade_strength;

    let primary_gain = bright * primary_fade;
    let secondary_gain = bright * secondary_fade;

    let tint_r = sanitize_nonneg(params.color[0]).min(16.0);
    let tint_g = sanitize_nonneg(params.color[1]).min(16.0);
    let tint_b = sanitize_nonneg(params.color[2]).min(16.0);

    let chroma_mul = (sanitize_nonneg(params.chromatic_spread) / 100.0).clamp(0.0, 4.0);
    let spike_mul = sanitize_nonneg(params.star_spikes) / 100.0;
    let fan_mul = sanitize_nonneg(params.chroma_fan_intensity) / 100.0;
    let ring_mul = sanitize_nonneg(params.ring_halo_intensity) / 100.0;
    let ghost_mul = sanitize_nonneg(params.ghost_intensity) / 100.0;
    let mix = (sanitize_nonneg(params.mix) / 100.0).clamp(0.0, 1.0);

    let g = &preset.glow;
    let sp = &preset.spikes;
    let st = &preset.streak;
    let cf = &preset.chroma_fan;
    let rh = &preset.ring_halo;

    let spike_count = if params.spike_count > 0 {
        params.spike_count.min(32)
    } else {
        sp.count
    };
    let spike_len = (sp.length * r_scaled).max(1.0);
    let spike_w = (sp.width * r_scaled).max(1.35);
    let sec_spike_n = if params.spike_count > 0 {
        0.0
    } else {
        sp.secondary_count as f32
    };
    let sec_spike_len = (sp.secondary_length * r_scaled).max(1.0);
    let sec_spike_w = (sp.secondary_width * r_scaled).max(1.45);

    let st1_ang = st.angle_offset_deg.to_radians() + rot_rad;
    let st2_ang = st.secondary_angle_deg.to_radians() + rot_rad;

    let fan_angle = if cf.track_axis {
        to_center_angle + cf.angle_offset_rad + rot_rad * 0.35
    } else {
        cf.angle_offset_rad + rot_rad
    };

    let ring_r = (rh.radius * r_scaled).max(2.0);
    let ring_w = (rh.width * r_scaled).max(1.2);
    let ring_disp = rh.dispersion * chroma_mul;
    let ring_sec_r = ring_r * rh.secondary_scale;
    let ring_sec_w = (rh.secondary_width * r_scaled).max(1.0);

    // Precompute ghost bounding boxes and chromatic positions.
    let mut ghosts = Vec::with_capacity(preset.ghosts.len());
    if ghost_mul > 1e-6 && secondary_gain > 1e-6 {
        let g_gain = ghost_mul * preset.ghost_global_gain * secondary_gain;
        let disp_base = preset.ghost_chromatic_base * chroma_mul;

        for elem in preset.ghosts {
            let rad_g = (elem.radius * r_scaled).max(1.2);
            let d = elem.dispersion * disp_base;
            let shift_t = d * 0.022;
            let scale_shift = d * 0.024;

            // When the flare is very close to center, gently spread ghosts along rot_rad
            // so concentric rings/polygons stay gracefully centered without degenerate shifts.
            let cx_g = cx + elem.axis_pos * vx;
            let cy_g = cy + elem.axis_pos * vy;
            let cx_r = cx + (elem.axis_pos + shift_t) * vx;
            let cy_r = cy + (elem.axis_pos + shift_t) * vy;
            let cx_b = cx + (elem.axis_pos - shift_t) * vx;
            let cy_b = cy + (elem.axis_pos - shift_t) * vy;

            let rad_r = (rad_g * (1.0 + scale_shift)).max(1.0);
            let rad_b = (rad_g * (1.0 - scale_shift)).max(1.0);

            let (rot_g, extent_mul) = match elem.shape {
                GhostShape::Polygon { rot_deg, .. } => (rot_deg.to_radians() + rot_rad, 1.32),
                GhostShape::Ellipse {
                    aspect,
                    rot_deg,
                    align_axis,
                    ..
                } => {
                    let base = if align_axis { axis_angle } else { 0.0 };
                    let a = aspect.max(1.0 / aspect.max(0.1));
                    (base + rot_deg.to_radians() + rot_rad, a * 1.45 + 0.25)
                }
                GhostShape::CausticArc { rot_deg, .. } => {
                    (axis_angle + rot_deg.to_radians(), 1.35)
                }
                GhostShape::SoftRing { thickness, .. } => (0.0, 1.35 + thickness),
                GhostShape::SoftDisc { .. } => (0.0, 1.45),
            };

            let pad_r = rad_r.max(rad_g).max(rad_b) * extent_mul + 2.0;
            let min_x = cx_r.min(cx_g).min(cx_b) - pad_r;
            let max_x = cx_r.max(cx_g).max(cx_b) + pad_r;
            let min_y = cy_r.min(cy_g).min(cy_b) - pad_r;
            let max_y = cy_r.max(cy_g).max(cy_b) + pad_r;

            if max_x < 0.0 || max_y < 0.0 || min_x >= w as f32 || min_y >= h as f32 {
                continue;
            }

            let x0 = min_x.floor().max(0.0) as usize;
            let y0 = min_y.floor().max(0.0) as usize;
            let x1 = max_x.ceil().min(w as f32).max(0.0) as usize;
            let y1 = max_y.ceil().min(h as f32).max(0.0) as usize;
            if x1 <= x0 || y1 <= y0 {
                continue;
            }

            let eg = elem.intensity * g_gain;
            ghosts.push(PreparedGhost {
                elem: *elem,
                cx_r,
                cy_r,
                cx_g,
                cy_g,
                cx_b,
                cy_b,
                rad_r,
                rad_g,
                rad_b,
                cos_rot: rot_g.cos(),
                sin_rot: rot_g.sin(),
                gain_r: eg * elem.color[0] * tint_r,
                gain_g: eg * elem.color[1] * tint_g,
                gain_b: eg * elem.color[2] * tint_b,
                x0,
                y0,
                x1,
                y1,
            });
        }
    }

    let extras_ctx = extras::prepare(
        lx,
        ly,
        [ox, oy],
        lw,
        lh,
        r_scaled,
        secondary_gain,
        rot_rad,
        [tint_r, tint_g, tint_b],
        &params.extras,
    );

    FrameCtx {
        preset,
        w,
        lx,
        ly,
        ref_dim,
        r_scaled,
        rot_rad,
        axis_angle,
        core_r: (g.core_radius * r_scaled).max(0.8),
        inner_r: (g.inner_radius * r_scaled).max(2.0),
        outer_r: (g.outer_radius * r_scaled).max(6.0),
        spike_gain: sp.intensity * spike_mul * primary_gain,
        spike_n: spike_count as f32,
        spike_len,
        spike_w,
        spike_rot: sp.angle_offset_deg.to_radians() + rot_rad,
        sec_spike_n,
        sec_spike_len,
        sec_spike_w,
        sec_spike_rot: sp.secondary_offset_deg.to_radians() + rot_rad,
        micro_rays_gain: sp.micro_rays * spike_mul * primary_gain,
        micro_r: (sp.micro_radius * r_scaled).max(2.0),
        streak1_gain: st.intensity * primary_gain,
        streak1_len: (st.length * r_scaled).max(4.0),
        streak1_thk: (st.thickness * r_scaled).max(0.85),
        streak1_cos: st1_ang.cos(),
        streak1_sin: st1_ang.sin(),
        streak2_gain: st.secondary_intensity * primary_gain,
        streak2_len: (st.secondary_length * r_scaled).max(4.0),
        streak2_thk: (st.secondary_thickness * r_scaled).max(1.0),
        streak2_cos: st2_ang.cos(),
        streak2_sin: st2_ang.sin(),
        fan_gain: cf.intensity * fan_mul * secondary_gain,
        fan_r: (cf.radius * r_scaled).max(3.0),
        fan_w: (cf.width * r_scaled).max(2.0),
        fan_angle,
        ring_gain: rh.intensity * ring_mul * secondary_gain,
        ring_r,
        ring_w,
        ring_disp,
        ring_sec_r,
        ring_sec_w,
        ring_sec_gain: rh.secondary_intensity * ring_mul * secondary_gain,
        ring_cos: rot_rad.cos(),
        ring_sin: rot_rad.sin(),
        primary_gain,
        tint_r,
        tint_g,
        tint_b,
        chroma_mul,
        mix,
        mode: params.render_mode,
        ghosts,
        extras: extras_ctx,
    }
}

/// Evaluate exact 2D regular polygon signed distance (`< 0` inside, `> 0` outside).
#[inline]
fn polygon_sdf(px: f32, py: f32, sides: u32, radius: f32, roundness: f32) -> f32 {
    let n = sides.max(3) as f32;
    let half = PI / n;
    let sector = TAU / n;
    let d = (px * px + py * py).sqrt();
    let theta = py.atan2(px);
    let a = theta.rem_euclid(sector) - half;
    let lx = d * a.cos();
    let ly = (d * a.sin()).abs();

    let round_r = (roundness.clamp(0.0, 0.45)) * radius;
    let apothem = (radius * half.cos() - round_r).max(0.05 * radius);
    let half_edge = apothem * half.tan();
    let qx = lx - apothem;
    let qy = ly.min(half_edge);
    let dy = ly - qy;
    let raw = if qx >= 0.0 {
        (qx * qx + dy * dy).sqrt()
    } else if ly <= half_edge {
        qx
    } else {
        let ex = lx - apothem;
        let ey = ly - half_edge;
        let dist = (ex * ex + ey * ey).sqrt();
        if ex < 0.0 && ey < 0.0 {
            -dist
        } else {
            dist
        }
    };
    raw - round_r
}

/// Evaluate one scalar channel of a single optical ghost shape.
#[inline]
fn eval_ghost_channel(
    shape: GhostShape,
    dx: f32,
    dy: f32,
    radius: f32,
    cos_rot: f32,
    sin_rot: f32,
) -> f32 {
    match shape {
        GhostShape::SoftDisc { edge_bright } => {
            let d = (dx * dx + dy * dy).sqrt() / radius;
            if d >= 1.15 {
                return 0.0;
            }
            let body = 1.0 - smoothstep(0.72, 1.02, d);
            let rim = gaussian(d, 0.90, 0.085) * edge_bright;
            let soft = (1.0 - d * 0.55).max(0.0);
            body * (0.65 + 0.35 * soft) + rim
        }
        GhostShape::SoftRing {
            thickness,
            inner_fill,
        } => {
            let d = (dx * dx + dy * dy).sqrt() / radius;
            if d >= 1.35 {
                return 0.0;
            }
            let tw = thickness.clamp(0.04, 0.45);
            let ring = gaussian(d, 0.94, tw * 0.62);
            let inner = (1.0 - smoothstep(0.72, 1.0, d)) * inner_fill;
            ring + inner
        }
        GhostShape::Polygon {
            sides,
            roundness,
            edge_bright,
            ..
        } => {
            let rx = dx * cos_rot + dy * sin_rot;
            let ry = -dx * sin_rot + dy * cos_rot;
            let feather = (radius * 0.08).max(1.1);
            let sdf = polygon_sdf(rx, ry, sides, radius, roundness);
            if sdf > feather * 2.5 {
                return 0.0;
            }
            let body = 1.0 - smoothstep(-feather, feather, sdf);
            let norm_edge = (sdf + feather * 0.8) / (radius * 0.11).max(1.4);
            let rim = (-norm_edge * norm_edge).exp() * edge_bright * body.max(0.25);
            let radial = (rx * rx + ry * ry).sqrt() / radius;
            let shade = 0.72 + 0.28 * (1.0 - radial.clamp(0.0, 1.0));
            body * shade + rim
        }
        GhostShape::Ellipse {
            aspect,
            edge_bright,
            ..
        } => {
            let rx = dx * cos_rot + dy * sin_rot;
            let ry = -dx * sin_rot + dy * cos_rot;
            let a = aspect.max(0.15);
            let ex = rx / (radius * a);
            let ey = ry / radius;
            let d = (ex * ex + ey * ey).sqrt();
            if d >= 1.3 {
                return 0.0;
            }
            let body = (-(d * d) * 2.2).exp() * (1.0 - smoothstep(0.85, 1.18, d));
            let rim = gaussian(d, 0.88, 0.10) * edge_bright;
            body + rim
        }
        GhostShape::CausticArc {
            inner_frac,
            half_arc_rad,
            ..
        } => {
            let rx = dx * cos_rot + dy * sin_rot;
            let ry = -dx * sin_rot + dy * cos_rot;
            let d = (rx * rx + ry * ry).sqrt() / radius;
            if d >= 1.18 || d < inner_frac * 0.7 {
                return 0.0;
            }
            let mid = 0.5 * (1.0 + inner_frac);
            let hw = (0.5 * (1.0 - inner_frac)).max(0.05);
            let rad_env = gaussian(d, mid, hw * 0.78);
            let ang = ry.atan2(rx).abs();
            let ang_env = 1.0 - smoothstep(half_arc_rad * 0.35, half_arc_rad, ang);
            rad_env * ang_env
        }
    }
}

/// Evaluate primary source flare (glow + diffraction spikes + anamorphic streaks + chroma fan + ring halo).
#[inline]
fn eval_primary_flare(ctx: &FrameCtx<'_>, px: f32, py: f32) -> (f32, f32, f32) {
    let dx = px - ctx.lx;
    let dy = py - ctx.ly;
    let d2 = dx * dx + dy * dy;
    let d = d2.sqrt();
    let theta = dy.atan2(dx);

    let g = &ctx.preset.glow;
    let sp = &ctx.preset.spikes;
    let st = &ctx.preset.streak;
    let cf = &ctx.preset.chroma_fan;
    let rh = &ctx.preset.ring_halo;

    let mut r = 0.0f32;
    let mut gr = 0.0f32;
    let mut b = 0.0f32;

    // 1. Multi-layer optical glow core (incandescent center + Mie inner + atmospheric veil)
    if ctx.primary_gain > 1e-6 {
        let rc = d / ctx.core_r;
        let ri = d / ctx.inner_r;
        let ro = d / ctx.outer_r;

        let shimmer = if g.shimmer_amount > 0.0 {
            let s1 = (theta * g.shimmer_freq + ctx.rot_rad * 2.0).cos();
            let s2 = (theta * (g.shimmer_freq * 0.61 + 3.0) - ctx.rot_rad).sin();
            1.0 + g.shimmer_amount * (0.6 * s1 + 0.4 * s2)
        } else {
            1.0
        };

        let core_v = g.core_intensity / (1.0 + rc * rc).powf(1.85);
        let inner_v = g.inner_intensity * shimmer / (1.0 + ri * ri * 1.15) * (-ro * 0.45).exp();
        let outer_v = g.outer_intensity * (-ro * 1.25).exp() / (1.0 + 0.35 * ro * ro);

        // Hot incandescent core retains white purity even under strong global tint.
        let core_tr = 0.62 + 0.38 * ctx.tint_r;
        let core_tg = 0.62 + 0.38 * ctx.tint_g;
        let core_tb = 0.62 + 0.38 * ctx.tint_b;

        r += (core_v * g.core_color[0] * core_tr
            + inner_v * g.inner_color[0] * ctx.tint_r
            + outer_v * g.outer_color[0] * ctx.tint_r)
            * ctx.primary_gain;
        gr += (core_v * g.core_color[1] * core_tg
            + inner_v * g.inner_color[1] * ctx.tint_g
            + outer_v * g.outer_color[1] * ctx.tint_g)
            * ctx.primary_gain;
        b += (core_v * g.core_color[2] * core_tb
            + inner_v * g.inner_color[2] * ctx.tint_b
            + outer_v * g.outer_color[2] * ctx.tint_b)
            * ctx.primary_gain;
    }

    // 2. Primary + secondary aperture diffraction spikes with soft glow envelope & anti-aliased width
    if ctx.spike_gain > 1e-6 && ctx.spike_n >= 1.0 && d < ctx.spike_len * 3.2 {
        let a1 = theta - ctx.spike_rot;
        let ang_dist1 = (0.5 * ctx.spike_n * a1).sin().abs();
        let perp1 = d * ang_dist1;
        let w1 = ctx.spike_w * (1.0 + d / (ctx.spike_len * 1.4));
        let beam1 = 1.0 / (1.0 + (perp1 / w1).powf(2.0))
            + 0.24 / (1.0 + (perp1 / (w1 * 3.1)).powf(2.0));
        let radial1 =
            1.0 / (1.0 + (d / ctx.spike_len).powf(1.36)) * (-d / (ctx.spike_len * 1.38)).exp();
        let s1 = beam1 * radial1;

        if sp.chromatic * ctx.chroma_mul > 1e-3 {
            let cm = (sp.chromatic * ctx.chroma_mul).min(2.0);
            let freq = 22.0 / ctx.r_scaled.max(32.0);
            let mod_r = 1.0 + 0.24 * cm * ((d * freq * 0.90).cos());
            let mod_g = 1.0 + 0.16 * cm * ((d * freq * 1.02 + 1.4).cos());
            let mod_b = 1.0 + 0.26 * cm * ((d * freq * 1.15 + 2.8).cos());
            r += s1 * sp.color[0] * mod_r * ctx.tint_r * ctx.spike_gain;
            gr += s1 * sp.color[1] * mod_g * ctx.tint_g * ctx.spike_gain;
            b += s1 * sp.color[2] * mod_b * ctx.tint_b * ctx.spike_gain;
        } else {
            let v = s1 * ctx.spike_gain;
            r += v * sp.color[0] * ctx.tint_r;
            gr += v * sp.color[1] * ctx.tint_g;
            b += v * sp.color[2] * ctx.tint_b;
        }

        if ctx.sec_spike_n >= 1.0 && sp.secondary_intensity > 1e-6 && d < ctx.sec_spike_len * 3.0 {
            let a2 = theta - ctx.sec_spike_rot;
            let perp2 = d * (0.5 * ctx.sec_spike_n * a2).sin().abs();
            let w2 = ctx.sec_spike_w * (1.0 + d / (ctx.sec_spike_len * 1.5));
            let beam2 = 1.0 / (1.0 + (perp2 / w2).powf(2.0))
                + 0.20 / (1.0 + (perp2 / (w2 * 2.8)).powf(2.0));
            let rad2 = 1.0 / (1.0 + (d / ctx.sec_spike_len).powf(1.42))
                * (-d / (ctx.sec_spike_len * 1.32)).exp();
            let v2 = beam2 * rad2 * sp.secondary_intensity / sp.intensity.max(1e-4) * ctx.spike_gain;
            r += v2 * sp.secondary_color[0] * ctx.tint_r;
            gr += v2 * sp.secondary_color[1] * ctx.tint_g;
            b += v2 * sp.secondary_color[2] * ctx.tint_b;
        }
    }

    // Fine eyelash sunburst rays (dense organic radial shimmer)
    if ctx.micro_rays_gain > 1e-6 && d < ctx.micro_r * 2.4 {
        let m_ang = theta - ctx.rot_rad * 0.7;
        let ray_a = (m_ang * 19.0 + 0.4).sin().abs().powi(6);
        let ray_b = (m_ang * 31.0 - 1.1).cos().abs().powi(8);
        let ray_c = (m_ang * 13.0 + 2.2).sin().abs().powi(5);
        let comb = (0.55 * ray_a + 0.45 * ray_b + 0.30 * ray_c).min(1.5);
        let r_env = 1.0 / (1.0 + (d / (ctx.micro_r * 0.55)).powf(1.8))
            * (-d / ctx.micro_r).exp()
            * smoothstep(0.0, ctx.core_r * 1.2, d);
        let mv = comb * r_env * ctx.micro_rays_gain;
        r += mv * sp.micro_color[0] * ctx.tint_r;
        gr += mv * sp.micro_color[1] * ctx.tint_g;
        b += mv * sp.micro_color[2] * ctx.tint_b;
    }

    // 3. Cylindrical anamorphic streak(s)
    if ctx.streak1_gain > 1e-6 {
        let sx = dx * ctx.streak1_cos + dy * ctx.streak1_sin;
        let sy = -dx * ctx.streak1_sin + dy * ctx.streak1_cos;
        let ay = sy.abs();
        let ax = sx.abs();
        if ay < ctx.streak1_thk * 18.0 && ax < ctx.streak1_len * 3.4 {
            let v_core = (-(ay / ctx.streak1_thk).powf(1.55)).exp();
            let v_halo = 1.0 / (1.0 + (ay / (ctx.streak1_thk * 4.2)).powf(2.0));
            let h_fall = 1.0 / (1.0 + (ax / ctx.streak1_len).powf(1.38))
                * (-ax / (ctx.streak1_len * 2.1)).exp();
            let bead = 0.90 + 0.10 * (ax * 0.042 * (1080.0 / ctx.ref_dim.max(200.0))).cos();
            let c_str = v_core * h_fall * bead * ctx.streak1_gain;
            let h_str = v_halo * 0.34 * h_fall * ctx.streak1_gain;
            r += (c_str * st.color[0] + h_str * st.edge_color[0]) * ctx.tint_r;
            gr += (c_str * st.color[1] + h_str * st.edge_color[1]) * ctx.tint_g;
            b += (c_str * st.color[2] + h_str * st.edge_color[2]) * ctx.tint_b;
        }
    }
    if ctx.streak2_gain > 1e-6 {
        let sx = dx * ctx.streak2_cos + dy * ctx.streak2_sin;
        let sy = -dx * ctx.streak2_sin + dy * ctx.streak2_cos;
        let ay = sy.abs();
        let ax = sx.abs();
        if ay < ctx.streak2_thk * 12.0 && ax < ctx.streak2_len * 3.0 {
            let v_env = 1.0 / (1.0 + (ay / ctx.streak2_thk).powf(2.0));
            let h_env = 1.0 / (1.0 + (ax / ctx.streak2_len).powf(1.55))
                * (-ax / (ctx.streak2_len * 1.9)).exp();
            let s2 = v_env * h_env * ctx.streak2_gain;
            r += s2 * st.secondary_color[0] * ctx.tint_r;
            gr += s2 * st.secondary_color[1] * ctx.tint_g;
            b += s2 * st.secondary_color[2] * ctx.tint_b;
        }
    }

    // 4. Rainbow prism chroma fan arc around light source
    if ctx.fan_gain > 1e-6 {
        let spread_w = ctx.fan_w * (0.55 + 0.45 * ctx.chroma_mul.min(2.5));
        let dr = d - ctx.fan_r;
        if dr.abs() < spread_w * 2.2 {
            let adiff1 = wrap_angle_diff(theta, ctx.fan_angle).abs();
            let mut ang_env = 1.0 - smoothstep(cf.half_arc_rad * 0.28, cf.half_arc_rad, adiff1);
            if cf.dual_arc {
                let adiff2 = wrap_angle_diff(theta, ctx.fan_angle + PI).abs();
                let env2 = 1.0 - smoothstep(cf.half_arc_rad * 0.28, cf.half_arc_rad, adiff2);
                ang_env = ang_env.max(env2 * 0.85);
            }
            if ang_env > 1e-4 {
                let u = 0.5 + 0.5 * (dr / spread_w);
                let rad_env = gaussian(dr, 0.0, spread_w * 0.72);
                let striations = 1.0 - cf.ray_depth
                    + cf.ray_depth * (0.5 + 0.5 * (theta * cf.ray_freq + ctx.rot_rad * 3.0).cos());
                let spec = spectral_rgb(u);
                // Add a gentle luminous white core inside the rainbow prism arc for airy optics.
                let lift = 0.22 * rad_env;
                let fv = rad_env * ang_env * striations * ctx.fan_gain;
                r += (fv * (spec[0] + lift)) * ctx.tint_r;
                gr += (fv * (spec[1] + lift)) * ctx.tint_g;
                b += (fv * (spec[2] + lift)) * ctx.tint_b;
            }
        }
    }

    // 5. Spectral diffraction ring halo (optional elliptical aspect + secondary echo ring)
    if ctx.ring_gain > 1e-6 || ctx.ring_sec_gain > 1e-6 {
        let d_ring = if (rh.aspect - 1.0).abs() > 1e-3 {
            let rx = dx * ctx.ring_cos + dy * ctx.ring_sin;
            let ry = -dx * ctx.ring_sin + dy * ctx.ring_cos;
            let ey = ry * rh.aspect;
            (rx * rx + ey * ey).sqrt()
        } else {
            d
        };

        let azim = 0.82 + 0.18 * (theta - ctx.axis_angle).cos();

        if ctx.ring_gain > 1e-6 {
            let half_band = (ctx.ring_r * ctx.ring_disp.abs() + ctx.ring_w * 2.2).max(ctx.ring_w * 2.5);
            let dr = d_ring - ctx.ring_r;
            if dr.abs() < half_band * 1.45 {
                // Continuous visible-spectrum diffraction band blended with smooth core ring (no RGB gaps).
                let u = (0.5 + 0.5 * (dr / half_band.max(1.0))).clamp(0.0, 1.0);
                let env = gaussian(dr, 0.0, half_band * 0.62);
                let crisp = gaussian(dr, 0.0, ctx.ring_w * 0.85);
                let spec = spectral_rgb(u);
                let sm = rh.spectral_mix;
                let rv = ctx.ring_gain * azim;
                let base_r = (0.35 * crisp + 0.85 * env) * rh.tint[0];
                let base_g = (0.35 * crisp + 0.85 * env) * rh.tint[1];
                let base_b = (0.35 * crisp + 0.85 * env) * rh.tint[2];
                r += rv * (spec[0] * env * sm + base_r * (1.0 - sm * 0.72)) * ctx.tint_r;
                gr += rv * (spec[1] * env * sm + base_g * (1.0 - sm * 0.72)) * ctx.tint_g;
                b += rv * (spec[2] * env * sm + base_b * (1.0 - sm * 0.72)) * ctx.tint_b;
            }
        }

        if ctx.ring_sec_gain > 1e-6 && rh.secondary_scale > 0.1 {
            let disp2 = ctx.ring_disp * 0.65;
            let half_band2 = (ctx.ring_sec_r * disp2.abs() + ctx.ring_sec_w * 1.9).max(ctx.ring_sec_w * 2.2);
            let dr2 = d_ring - ctx.ring_sec_r;
            if dr2.abs() < half_band2 * 1.4 {
                let u2 = (0.5 + 0.5 * (dr2 / half_band2.max(1.0))).clamp(0.0, 1.0);
                let env2 = gaussian(dr2, 0.0, half_band2 * 0.65);
                let spec2 = spectral_rgb(u2);
                let sm2 = rh.spectral_mix * 0.75;
                let rv = ctx.ring_sec_gain * (0.86 + 0.14 * (theta * 2.0 - ctx.axis_angle).cos());
                r += rv * env2 * (spec2[0] * sm2 + rh.tint[0] * (1.0 - sm2)) * ctx.tint_r;
                gr += rv * env2 * (spec2[1] * sm2 + rh.tint[1] * (1.0 - sm2)) * ctx.tint_g;
                b += rv * env2 * (spec2[2] * sm2 + rh.tint[2] * (1.0 - sm2)) * ctx.tint_b;
            }
        }
    }

    if ctx.extras.active {
        let (er, eg, eb) = extras::eval(&ctx.extras, px, py);
        r += er;
        gr += eg;
        b += eb;
    }

    (sanitize_nonneg(r), sanitize_nonneg(gr), sanitize_nonneg(b))
}

/// Process a contiguous slice of image rows.
fn render_rows(ctx: &FrameCtx<'_>, start_y: usize, slice: &mut [f32]) {
    let w = ctx.w;
    let row_stride = w * 4;
    let num_rows = slice.len() / row_stride;

    // Collect indices of ghosts intersecting this row band for fast inner culling.
    let end_y = start_y + num_rows;
    let band_ghosts: Vec<&PreparedGhost> = ctx
        .ghosts
        .iter()
        .filter(|g| g.y0 < end_y && g.y1 > start_y)
        .collect();

    for local_y in 0..num_rows {
        let y = start_y + local_y;
        let py = y as f32 + 0.5;
        let row = &mut slice[local_y * row_stride..(local_y + 1) * row_stride];

        // Gather ghosts that cross this exact row.
        let mut active_ghosts = [0usize; 32];
        let mut active_len = 0usize;
        for (idx, g) in band_ghosts.iter().enumerate() {
            if y >= g.y0 && y < g.y1 && active_len < active_ghosts.len() {
                active_ghosts[active_len] = idx;
                active_len += 1;
            }
        }

        // Accumulate flare radiance across the row.
        // We keep a tiny row-local scratch buffer only if ghosts overlap this row;
        // otherwise we evaluate primary flare and composite straight in place!
        if active_len == 0 {
            for x in 0..w {
                let px = x as f32 + 0.5;
                let (fr, fg, fb) = eval_primary_flare(ctx, px, py);
                composite_pixel(&mut row[x * 4..x * 4 + 4], fr, fg, fb, ctx.mode, ctx.mix);
            }
        } else {
            let mut flare_row = vec![0.0f32; w * 3];
            for x in 0..w {
                let px = x as f32 + 0.5;
                let (fr, fg, fb) = eval_primary_flare(ctx, px, py);
                let o = x * 3;
                flare_row[o] = fr;
                flare_row[o + 1] = fg;
                flare_row[o + 2] = fb;
            }
            for &g_idx in &active_ghosts[..active_len] {
                let g = band_ghosts[g_idx];
                let x_start = g.x0;
                let x_end = g.x1.min(w);
                for x in x_start..x_end {
                    let px = x as f32 + 0.5;
                    let er = eval_ghost_channel(
                        g.elem.shape,
                        px - g.cx_r,
                        py - g.cy_r,
                        g.rad_r,
                        g.cos_rot,
                        g.sin_rot,
                    );
                    let eg = eval_ghost_channel(
                        g.elem.shape,
                        px - g.cx_g,
                        py - g.cy_g,
                        g.rad_g,
                        g.cos_rot,
                        g.sin_rot,
                    );
                    let eb = eval_ghost_channel(
                        g.elem.shape,
                        px - g.cx_b,
                        py - g.cy_b,
                        g.rad_b,
                        g.cos_rot,
                        g.sin_rot,
                    );
                    let o = x * 3;
                    flare_row[o] += sanitize_nonneg(er * g.gain_r);
                    flare_row[o + 1] += sanitize_nonneg(eg * g.gain_g);
                    flare_row[o + 2] += sanitize_nonneg(eb * g.gain_b);
                }
            }
            for x in 0..w {
                let o = x * 3;
                composite_pixel(
                    &mut row[x * 4..x * 4 + 4],
                    flare_row[o],
                    flare_row[o + 1],
                    flare_row[o + 2],
                    ctx.mode,
                    ctx.mix,
                );
            }
        }
    }
}

/// Composite sanitized flare radiance onto a premultiplied RGBA `f32` pixel.
///
/// EffectCraft's `over` compositor discards RGB wherever `alpha == 0.0`, so in
/// `Transparent` mode and on transparent pixels in `Composite` mode we derive clean
/// premultiplied unmult alpha from flare peak luminance: `fa = max(fr, fg, fb).clamp(0, 1)`.
#[inline]
fn composite_pixel(px: &mut [f32], fr: f32, fg: f32, fb: f32, mode: RenderMode, mix: f32) {
    let sr = sanitize(px[0]);
    let sg = sanitize(px[1]);
    let sb = sanitize(px[2]);
    let sa = sanitize(px[3]).clamp(0.0, 1.0);

    let r_f = sanitize_nonneg(fr);
    let g_f = sanitize_nonneg(fg);
    let b_f = sanitize_nonneg(fb);
    let fa = r_f.max(g_f).max(b_f).clamp(0.0, 1.0);

    let (or, og, ob, oa) = match mode {
        RenderMode::Composite => (
            sr + r_f,
            sg + g_f,
            sb + b_f,
            (sa + fa - sa * fa).clamp(0.0, 1.0),
        ),
        RenderMode::Transparent => (r_f, g_f, b_f, fa),
        RenderMode::Black => (r_f, g_f, b_f, 1.0),
    };

    if mix >= 1.0 - 1e-6 {
        px[0] = sanitize(or);
        px[1] = sanitize(og);
        px[2] = sanitize(ob);
        px[3] = sanitize(oa).clamp(0.0, 1.0);
    } else {
        let inv = 1.0 - mix;
        px[0] = sanitize(sr * inv + or * mix);
        px[1] = sanitize(sg * inv + og * mix);
        px[2] = sanitize(sb * inv + ob * mix);
        px[3] = sanitize(sa * inv + oa * mix).clamp(0.0, 1.0);
    }
}

/// Render `mos.lightfactory` in place onto a premultiplied RGBA `f32` buffer.
pub fn render(
    pixels: &mut [f32],
    width: usize,
    height: usize,
    origin: [f64; 2],
    layer_size: [f64; 2],
    view_scale: f64,
    time: f64,
    params: &Params,
) -> Result<(), String> {
    let expected = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "image dimensions overflow".to_string())?;
    if pixels.len() < expected {
        return Err(format!(
            "pixel buffer too small: got {}, expected {expected}",
            pixels.len()
        ));
    }
    if width == 0 || height == 0 {
        return Ok(());
    }

    // Bit-exact identity short-circuit when mix == 0.
    let mix = (sanitize_nonneg(params.mix) / 100.0).clamp(0.0, 1.0);
    if mix <= 0.0 {
        return Ok(());
    }

    let vs = if view_scale.is_finite() && view_scale > 0.0 {
        view_scale
    } else {
        1.0
    };
    let lw_px = if layer_size[0].is_finite() && layer_size[0] > 0.0 {
        layer_size[0] * vs
    } else {
        width as f64
    };
    let lh_px = if layer_size[1].is_finite() && layer_size[1] > 0.0 {
        layer_size[1] * vs
    } else {
        height as f64
    };
    let (resolved_pos, trigger_gain) = match params.extras.source_mode {
        SourceMode::ManualPoint => (params.position, 1.0_f32),
        SourceMode::BrightestSpot => {
            match extras::track_brightest_spot(
                &pixels[..expected],
                width,
                height,
                origin,
                [lw_px, lh_px],
                params.extras.track_threshold,
                params.extras.track_focus,
            ) {
                Some((tx, ty, tg)) => ([tx, ty], tg),
                None => (params.position, 0.0_f32),
            }
        }
    };
    let (flicker_b, flicker_s) = extras::flicker_factors(
        params.extras.flicker_amount,
        params.extras.flicker_speed,
        time,
    );

    let ctx = prepare_ctx(
        width,
        height,
        origin,
        layer_size,
        view_scale,
        params,
        resolved_pos,
        trigger_gain,
        flicker_b,
        flicker_s,
    );
    let row_stride = width * 4;
    let buf = &mut pixels[..expected];

    let max_threads = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 16);
    let min_rows_per_thread = 16usize;
    let n_threads = if height < min_rows_per_thread * 2 {
        1
    } else {
        (height / min_rows_per_thread).clamp(1, max_threads)
    };

    if n_threads <= 1 {
        render_rows(&ctx, 0, buf);
    } else {
        let rows_per_chunk = height.div_ceil(n_threads);
        let chunk_floats = rows_per_chunk * row_stride;
        thread::scope(|s| {
            for (chunk_idx, chunk) in buf.chunks_mut(chunk_floats).enumerate() {
                let start_y = chunk_idx * rows_per_chunk;
                let ctx_ref = &ctx;
                s.spawn(move || {
                    render_rows(ctx_ref, start_y, chunk);
                });
            }
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mean_rgb(buf: &[f32]) -> (f32, f32, f32) {
        let n = (buf.len() / 4).max(1) as f32;
        let mut r = 0.0;
        let mut g = 0.0;
        let mut b = 0.0;
        for px in buf.chunks_exact(4) {
            r += px[0];
            g += px[1];
            b += px[2];
        }
        (r / n, g / n, b / n)
    }

    fn all_finite(buf: &[f32]) -> bool {
        buf.iter().all(|v| v.is_finite())
    }

    #[test]
    fn mix_zero_is_bit_exact_identity() {
        let w = 64;
        let h = 48;
        let orig: Vec<f32> = (0..w * h * 4)
            .map(|i| ((i * 37) % 100) as f32 / 100.0)
            .collect();
        let mut buf = orig.clone();
        let params = Params {
            position: [24.0, 18.0],
            mix: 0.0,
            ..Params::default()
        };
        render(&mut buf, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &params).unwrap();
        assert_eq!(buf.len(), orig.len());
        for (a, b) in buf.iter().zip(orig.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn all_six_presets_render_distinct_finite_flares() {
        let w = 160;
        let h = 90;
        let mut means = Vec::new();
        for p in 0..presets::PRESET_COUNT as u32 {
            let mut buf = vec![0.0f32; w * h * 4];
            let params = Params {
                preset: p,
                position: [w as f32 * 0.35, h as f32 * 0.34],
                render_mode: RenderMode::Transparent,
                ..Params::default()
            };
            render(&mut buf, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &params).unwrap();
            assert!(all_finite(&buf), "preset {p} produced non-finite pixel");
            let m = mean_rgb(&buf);
            assert!(m.0 + m.1 + m.2 > 0.02, "preset {p} rendered empty frame: {m:?}");
            // Unmult alpha invariant: wherever RGB > 0, alpha > 0
            for px in buf.chunks_exact(4) {
                let peak = px[0].max(px[1]).max(px[2]);
                if peak > 1e-6 {
                    assert!(px[3] > 0.0, "preset {p} lost unmult alpha at peak {peak}");
                }
            }
            means.push(m);
        }
        // Verify presets are visually distinct in color balance/energy
        for i in 0..means.len() {
            for j in (i + 1)..means.len() {
                let diff = (means[i].0 - means[j].0).abs()
                    + (means[i].1 - means[j].1).abs()
                    + (means[i].2 - means[j].2).abs();
                assert!(
                    diff > 0.005,
                    "presets {i} and {j} unexpectedly similar: {:?} vs {:?}",
                    means[i],
                    means[j]
                );
            }
        }
    }

    #[test]
    fn edge_fade_dims_outside_source() {
        let w = 160;
        let h = 90;
        let mut center_buf = vec![0.0f32; w * h * 4];
        let mut out_fade = vec![0.0f32; w * h * 4];
        let mut out_nofade = vec![0.0f32; w * h * 4];

        let p_center = Params {
            position: [80.0, 45.0],
            edge_fade: 100.0,
            render_mode: RenderMode::Black,
            ..Params::default()
        };
        let p_out_fade = Params {
            position: [-30.0, 45.0],
            edge_fade: 100.0,
            render_mode: RenderMode::Black,
            ..Params::default()
        };
        let p_out_nofade = Params {
            position: [-30.0, 45.0],
            edge_fade: 0.0,
            render_mode: RenderMode::Black,
            ..Params::default()
        };
        render(&mut center_buf, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p_center).unwrap();
        render(&mut out_fade, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p_out_fade).unwrap();
        render(&mut out_nofade, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p_out_nofade).unwrap();

        let mc = mean_rgb(&center_buf);
        let mf = mean_rgb(&out_fade);
        let mn = mean_rgb(&out_nofade);
        assert!(mc.0 + mc.1 + mc.2 > 0.05);
        assert!(mf.0 + mf.1 + mf.2 < 1e-4, "expected full fade outside edge, got {mf:?}");
        assert!(mn.0 + mn.1 + mn.2 > 0.01, "expected visible spill when edge_fade=0, got {mn:?}");
    }

    #[test]
    fn sanitizes_nan_and_inf_inputs_and_pixels() {
        let w = 64;
        let h = 48;
        let mut buf = vec![f32::NAN; w * h * 4];
        buf[0] = f32::INFINITY;
        buf[1] = f32::NEG_INFINITY;
        let params = Params {
            position: [32.0, 24.0],
            brightness: 120.0,
            scale: 100.0,
            render_mode: RenderMode::Composite,
            mix: 100.0,
            ..Params::default()
        };
        render(&mut buf, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &params).unwrap();
        assert!(all_finite(&buf));
    }

    #[test]
    fn chroma_fan_and_ring_halo_visibly_contribute() {
        let w = 160;
        let h = 90;
        let mut base = vec![0.0f32; w * h * 4];
        let mut with_fan = vec![0.0f32; w * h * 4];
        let mut with_ring = vec![0.0f32; w * h * 4];

        let p_base = Params {
            position: [80.0, 45.0],
            chroma_fan_intensity: 0.0,
            ring_halo_intensity: 0.0,
            render_mode: RenderMode::Black,
            ..Params::default()
        };
        let p_fan = Params {
            chroma_fan_intensity: 200.0,
            ..p_base
        };
        let p_ring = Params {
            ring_halo_intensity: 200.0,
            ..p_base
        };

        render(&mut base, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p_base).unwrap();
        render(&mut with_fan, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p_fan).unwrap();
        render(&mut with_ring, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p_ring).unwrap();

        let sum_diff = |a: &[f32], b: &[f32]| -> f32 {
            a.iter().zip(b.iter()).map(|(x, y)| (x - y).abs()).sum::<f32>() / (w * h) as f32
        };
        let peak_diff = |a: &[f32], b: &[f32]| -> f32 {
            a.iter().zip(b.iter()).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max)
        };
        let fan_mean = sum_diff(&base, &with_fan);
        let fan_peak = peak_diff(&base, &with_fan);
        let ring_mean = sum_diff(&base, &with_ring);
        let ring_peak = peak_diff(&base, &with_ring);
        assert!(fan_mean > 0.002 && fan_peak > 0.25, "fan mean={fan_mean} peak={fan_peak}");
        assert!(ring_mean > 0.002 && ring_peak > 0.25, "ring mean={ring_mean} peak={ring_peak}");
    }
}
