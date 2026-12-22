// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! EffectCraft API 2 manifest and flat-parameter decoder for `mos.lightfactory`.

use crate::engine::{self, Params, RenderMode};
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
#[allow(dead_code)]
pub const FLAT_LEN: usize = 19;

pub fn manifest() -> Value {
    json!({
        "api": 2,
        "id": EFFECT_ID,
        "name": "mos_光工厂",
        "category": "MOS 光效",
        "version": "1.0.0",
        "author": "MOSSLS",
        "description": "多元件光学镜头光晕插件：内置 6 款真实光学预设（105mm 经典、变形宽银幕蓝、星芒滤镜、烈日耀斑、科幻光环、金色圣光），支持彩虹棱镜扇光、光谱衍射光环、星芒控制、镜头边缘遮挡衰减与透明/黑底独立输出。",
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
            }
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
