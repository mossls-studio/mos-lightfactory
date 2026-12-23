// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! EffectCraft API 2 manifest and flat-parameter decoder for `mos.lightfactory`.

use crate::engine::{self, Params, RenderMode};
use crate::extras::{ExtrasParams, SourceMode};
use serde_json::{json, Value};

pub const EFFECT_ID: &str = "mos.lightfactory";

// Flat parameter indices (19 f64 values, 0 text/hidden values)
pub const I_PRESET: usize = 0;
pub const I_POS_X: usize = 1;
pub const I_POS_Y: usize = 2;
pub const I_BRIGHTNESS: usize = 3;
pub const I_SCALE: usize = 4;
pub const I_ANGLE: usize = 5;
pub const I_COLOR_R: usize = 6;
pub const I_COLOR_G: usize = 7;
pub const I_COLOR_B: usize = 8;
#[allow(dead_code)]
pub const I_COLOR_A: usize = 9;
pub const I_STAR_SPIKES: usize = 10;
pub const I_SPIKE_COUNT: usize = 11;
pub const I_CHROMA_FAN: usize = 12;
pub const I_RING_HALO: usize = 13;
pub const I_GHOST_INTENSITY: usize = 14;
pub const I_CHROMATIC_SPREAD: usize = 15;
pub const I_EDGE_FADE: usize = 16;
pub const I_RENDER_MODE: usize = 17;
pub const I_MIX: usize = 18;
// Merged optical-flares extensions (slots 19..35)
pub const I_SOURCE_MODE: usize = 19;
pub const I_TRACK_THRESHOLD: usize = 20;
pub const I_TRACK_FOCUS: usize = 21;
pub const I_STREAK_INTENSITY: usize = 22;
pub const I_STREAK_LENGTH: usize = 23;
pub const I_STREAK_ANGLE: usize = 24;
pub const I_STREAK_THICKNESS: usize = 25;
pub const I_IRIS_INTENSITY: usize = 26;
pub const I_IRIS_COUNT: usize = 27;
pub const I_IRIS_BLADES: usize = 28;
pub const I_IRIS_ROTATION: usize = 29;
pub const I_IRIS_DISPERSION: usize = 30;
pub const I_LENS_DIRT: usize = 31;
pub const I_DIRT_SEED: usize = 32;
pub const I_FLICKER_AMOUNT: usize = 33;
pub const I_FLICKER_SPEED: usize = 34;
#[allow(dead_code)]
pub const FLAT_LEN: usize = 35;

pub fn manifest() -> Value {
    json!({
        "api": 2,
        "id": EFFECT_ID,
        "name": "mos_光工厂",
        "category": "MOS 光效",
        "version": "1.1.0",
        "author": "MOSSLS",
        "description": "多元件光学镜头光晕（已合并镜头光晕）：内置 6 款真实光学预设、彩虹棱镜扇光、光谱衍射光环、边缘遮挡衰减，并新增画面亮部追踪、变形宽银幕拉丝、多边形虹膜叶片光斑、镜头脏污与确定性闪烁。",
        "params": [
            {
                "id": "preset",
                "name": "光学预设",
                "type": "popup",
                "default": 0,
                "options": [
                    "105mm 经典",
                    "变形宽银幕蓝",
                    "星芒滤镜",
                    "烈日耀斑",
                    "科幻光环",
                    "金色圣光"
                ]
            },
            {
                "id": "position",
                "name": "光源位置",
                "type": "point",
                "default": [0.35, 0.34]
            },
            {
                "id": "brightness",
                "name": "亮度 %",
                "type": "slider",
                "default": 100,
                "min": 0,
                "max": 400,
                "sliderMax": 200,
                "decimals": 1
            },
            {
                "id": "scale",
                "name": "缩放 %",
                "type": "slider",
                "default": 100,
                "min": 10,
                "max": 400,
                "sliderMax": 250,
                "decimals": 1
            },
            {
                "id": "angle",
                "name": "旋转角度",
                "type": "angle",
                "default": 0
            },
            {
                "id": "color",
                "name": "全局染色",
                "type": "color",
                "default": [1.0, 1.0, 1.0, 1.0]
            },
            {
                "id": "star_spikes",
                "name": "星芒强度 %",
                "type": "slider",
                "group": "光学元件",
                "default": 100,
                "min": 0,
                "max": 300,
                "sliderMax": 200,
                "decimals": 1
            },
            {
                "id": "spike_count",
                "name": "星芒条数 (0=自动)",
                "type": "slider",
                "group": "光学元件",
                "default": 0,
                "min": 0,
                "max": 24,
                "sliderMax": 16,
                "integer": true,
                "decimals": 0
            },
            {
                "id": "chroma_fan_intensity",
                "name": "彩虹棱镜扇光 %",
                "type": "slider",
                "group": "光学元件",
                "default": 100,
                "min": 0,
                "max": 300,
                "sliderMax": 200,
                "decimals": 1
            },
            {
                "id": "ring_halo_intensity",
                "name": "衍射光环强度 %",
                "type": "slider",
                "group": "光学元件",
                "default": 100,
                "min": 0,
                "max": 300,
                "sliderMax": 200,
                "decimals": 1
            },
            {
                "id": "ghost_intensity",
                "name": "鬼影光斑强度 %",
                "type": "slider",
                "group": "光学元件",
                "default": 100,
                "min": 0,
                "max": 300,
                "sliderMax": 200,
                "decimals": 1
            },
            {
                "id": "chromatic_spread",
                "name": "色散分离 %",
                "type": "slider",
                "group": "光学元件",
                "default": 100,
                "min": 0,
                "max": 250,
                "sliderMax": 200,
                "decimals": 1
            },
            {
                "id": "edge_fade",
                "name": "边缘遮挡衰减 %",
                "type": "slider",
                "group": "边缘与输出",
                "default": 80,
                "min": 0,
                "max": 100,
                "decimals": 1
            },
            {
                "id": "render_mode",
                "name": "渲染模式",
                "type": "popup",
                "group": "边缘与输出",
                "default": 0,
                "options": [
                    "叠加到原图",
                    "透明背景 (Unmult)",
                    "黑底独立输出"
                ]
            },
            {
                "id": "mix",
                "name": "总体混合 %",
                "type": "slider",
                "group": "边缘与输出",
                "default": 100,
                "min": 0,
                "max": 100,
                "decimals": 1
            },
            // Merged from mos_镜头光晕: Light Tracking
            {"id": "source_mode", "name": "光源模式", "type": "popup", "group": "光源追踪", "options": ["手动点位", "画面亮部追踪"], "default": 0},
            {"id": "track_threshold", "name": "亮度触发阈值 %", "type": "slider", "group": "光源追踪", "default": 65.0, "min": 0.0, "max": 100.0, "decimals": 1},
            {"id": "track_focus", "name": "追踪锐度 %", "type": "slider", "group": "光源追踪", "default": 50.0, "min": 0.0, "max": 100.0, "decimals": 1},
            // Anamorphic Streak
            {"id": "streak_intensity", "name": "拉丝强度 %", "type": "slider", "group": "变形拉丝", "default": 0.0, "min": 0.0, "max": 400.0, "sliderMax": 200.0, "decimals": 1},
            {"id": "streak_length", "name": "拉丝长度 %", "type": "slider", "group": "变形拉丝", "default": 100.0, "min": 10.0, "max": 300.0, "sliderMin": 25.0, "sliderMax": 200.0, "decimals": 1},
            {"id": "streak_angle", "name": "拉丝角度", "type": "angle", "group": "变形拉丝", "default": 0.0},
            {"id": "streak_thickness", "name": "拉丝粗细 %", "type": "slider", "group": "变形拉丝", "default": 100.0, "min": 15.0, "max": 300.0, "sliderMin": 25.0, "sliderMax": 200.0, "decimals": 1},
            // Polygonal Iris Ghosts
            {"id": "iris_intensity", "name": "光斑强度 %", "type": "slider", "group": "虹膜光斑", "default": 0.0, "min": 0.0, "max": 400.0, "sliderMax": 200.0, "decimals": 1},
            {"id": "iris_count", "name": "光斑数量", "type": "slider", "group": "虹膜光斑", "default": 8, "min": 0, "max": 16, "integer": true, "decimals": 0},
            {"id": "iris_blades", "name": "光圈叶片数", "type": "slider", "group": "虹膜光斑", "default": 6, "min": 0, "max": 12, "integer": true, "decimals": 0},
            {"id": "iris_rotation", "name": "叶片旋转", "type": "angle", "group": "虹膜光斑", "default": 15.0},
            {"id": "iris_dispersion", "name": "光谱色散 %", "type": "slider", "group": "虹膜光斑", "default": 55.0, "min": 0.0, "max": 100.0, "decimals": 1},
            // Lens Dirt
            {"id": "lens_dirt", "name": "镜头脏污 %", "type": "slider", "group": "镜头脏污", "default": 0.0, "min": 0.0, "max": 100.0, "decimals": 1},
            {"id": "dirt_seed", "name": "脏污随机种子", "type": "slider", "group": "镜头脏污", "default": 42, "min": 0, "max": 9999, "sliderMax": 200, "integer": true, "decimals": 0},
            // Flicker
            {"id": "flicker_amount", "name": "闪烁幅度 %", "type": "slider", "group": "闪烁动画", "default": 0.0, "min": 0.0, "max": 100.0, "decimals": 1},
            {"id": "flicker_speed", "name": "闪烁速度", "type": "slider", "group": "闪烁动画", "default": 4.0, "min": 0.1, "max": 30.0, "sliderMax": 15.0, "decimals": 1}
        ]
    })
}

#[inline]
fn get_f64(flat: &[f64], idx: usize, default: f64) -> f64 {
    flat.get(idx)
        .copied()
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

pub fn parse_params(
    flat: &[f64],
    _texts: &[String],
    origin: [f64; 2],
    layer_size: [f64; 2],
    scale: f64,
) -> Params {
    let vs = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let ox = if origin[0].is_finite() { origin[0] } else { 0.0 };
    let oy = if origin[1].is_finite() { origin[1] } else { 0.0 };
    let lw = if layer_size[0].is_finite() && layer_size[0] > 0.0 {
        layer_size[0] * vs
    } else {
        1920.0 * vs
    };
    let lh = if layer_size[1].is_finite() && layer_size[1] > 0.0 {
        layer_size[1] * vs
    } else {
        1080.0 * vs
    };

    let def_px = ox + lw * 0.35;
    let def_py = oy + lh * 0.34;

    let preset = get_f64(flat, I_PRESET, 0.0).round().clamp(0.0, 5.0) as u32;
    let spike_count = get_f64(flat, I_SPIKE_COUNT, 0.0).round().clamp(0.0, 24.0) as u32;
    let mode_idx = get_f64(flat, I_RENDER_MODE, 0.0).round() as i32;

    Params {
        preset,
        position: [
            get_f64(flat, I_POS_X, def_px) as f32,
            get_f64(flat, I_POS_Y, def_py) as f32,
        ],
        brightness: get_f64(flat, I_BRIGHTNESS, 100.0).clamp(0.0, 400.0) as f32,
        scale: get_f64(flat, I_SCALE, 100.0).clamp(10.0, 400.0) as f32,
        angle_deg: get_f64(flat, I_ANGLE, 0.0) as f32,
        color: [
            get_f64(flat, I_COLOR_R, 1.0).max(0.0) as f32,
            get_f64(flat, I_COLOR_G, 1.0).max(0.0) as f32,
            get_f64(flat, I_COLOR_B, 1.0).max(0.0) as f32,
        ],
        star_spikes: get_f64(flat, I_STAR_SPIKES, 100.0).clamp(0.0, 300.0) as f32,
        spike_count,
        chroma_fan_intensity: get_f64(flat, I_CHROMA_FAN, 100.0).clamp(0.0, 300.0) as f32,
        ring_halo_intensity: get_f64(flat, I_RING_HALO, 100.0).clamp(0.0, 300.0) as f32,
        ghost_intensity: get_f64(flat, I_GHOST_INTENSITY, 100.0).clamp(0.0, 300.0) as f32,
        chromatic_spread: get_f64(flat, I_CHROMATIC_SPREAD, 100.0).clamp(0.0, 250.0) as f32,
        edge_fade: get_f64(flat, I_EDGE_FADE, 80.0).clamp(0.0, 100.0) as f32,
        render_mode: RenderMode::from_i32(mode_idx),
        mix: get_f64(flat, I_MIX, 100.0).clamp(0.0, 100.0) as f32,
        extras: ExtrasParams {
            source_mode: SourceMode::from_i32(get_f64(flat, I_SOURCE_MODE, 0.0).round() as i32),
            track_threshold: (get_f64(flat, I_TRACK_THRESHOLD, 65.0) * 0.01).clamp(0.0, 1.0) as f32,
            track_focus: (get_f64(flat, I_TRACK_FOCUS, 50.0) * 0.01).clamp(0.0, 1.0) as f32,
            streak_intensity: (get_f64(flat, I_STREAK_INTENSITY, 0.0) * 0.01).clamp(0.0, 4.0) as f32,
            streak_length: (get_f64(flat, I_STREAK_LENGTH, 100.0) * 0.01).clamp(0.1, 3.0) as f32,
            streak_angle_rad: (get_f64(flat, I_STREAK_ANGLE, 0.0) as f32).to_radians(),
            streak_thickness: (get_f64(flat, I_STREAK_THICKNESS, 100.0) * 0.01).clamp(0.15, 3.0) as f32,
            iris_intensity: (get_f64(flat, I_IRIS_INTENSITY, 0.0) * 0.01).clamp(0.0, 4.0) as f32,
            iris_count: get_f64(flat, I_IRIS_COUNT, 8.0).round().clamp(0.0, 16.0) as u32,
            iris_blades: get_f64(flat, I_IRIS_BLADES, 6.0).round().clamp(0.0, 12.0) as u32,
            iris_rotation_rad: (get_f64(flat, I_IRIS_ROTATION, 15.0) as f32).to_radians(),
            iris_dispersion: (get_f64(flat, I_IRIS_DISPERSION, 55.0) * 0.01).clamp(0.0, 1.0) as f32,
            lens_dirt: (get_f64(flat, I_LENS_DIRT, 0.0) * 0.01).clamp(0.0, 1.0) as f32,
            dirt_seed: get_f64(flat, I_DIRT_SEED, 42.0).round().clamp(0.0, 9999.0) as u32,
            flicker_amount: (get_f64(flat, I_FLICKER_AMOUNT, 0.0) * 0.01).clamp(0.0, 1.0) as f32,
            flicker_speed: get_f64(flat, I_FLICKER_SPEED, 4.0).clamp(0.1, 30.0) as f32,
        },
    }
}

pub fn padding_from_flat(flat: &[f64], scale: f64) -> u32 {
    let params = parse_params(flat, &[], [0.0, 0.0], [1920.0, 1080.0], scale);
    engine::padding(&params, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_api2_schema() {
        let m = manifest();
        assert_eq!(m["api"], 2);
        assert_eq!(m["id"], EFFECT_ID);
        let params = m["params"].as_array().unwrap();
        let mut flat_count = 0usize;
        for p in params {
            match p["type"].as_str().unwrap() {
                "slider" => {
                    let min = p["min"].as_f64().unwrap();
                    let def = p["default"].as_f64().unwrap();
                    let max = p["max"].as_f64().unwrap();
                    assert!(min <= def && def <= max, "bad slider bounds on {}", p["id"]);
                    let smin = p.get("sliderMin").and_then(|v| v.as_f64()).unwrap_or(min);
                    let smax = p.get("sliderMax").and_then(|v| v.as_f64()).unwrap_or(max);
                    assert!(smin <= smax, "bad sliderMin/Max on {}", p["id"]);
                    flat_count += 1;
                }
                "angle" | "checkbox" | "layer" => flat_count += 1,
                "popup" => {
                    let opts = p["options"].as_array().unwrap();
                    let def = p["default"].as_u64().unwrap() as usize;
                    assert!(def < opts.len(), "bad popup default on {}", p["id"]);
                    flat_count += 1;
                }
                "point" => flat_count += 2,
                "point3" => flat_count += 3,
                "color" => flat_count += 4,
                "text" | "hidden" => {}
                other => panic!("unexpected param type {other}"),
            }
        }
        assert_eq!(flat_count, FLAT_LEN);
    }
}
