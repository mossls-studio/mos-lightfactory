# mos_光工厂 / mos_lightfactory

EffectCraft 外部效果辅助程序（`mos.lightfactory`，分类 `MOS 光效 / MOS Light`），版本 **v1.0.0**。

- 对应 AE 原插件概念：uni.Knoll Light Factory EZ (`Universe_Knoll_Light_Factory_EZ`)（完全原创 clean-room 光学实现）
- 许可：Apache-2.0（见 `LICENSE`）
- 状态：**v1.0.0 已实现并完成单元测试、协议验证与 `effectcraft-cli` 端到端渲染验证**

## 主要特性

- **纯 Rust 光学渲染核心**（`helper/src/engine.rs` + `helper/src/presets.rs`，零 JSON/I/O/语言依赖），通过 `std::thread::scope` 并行加速。
- **6 款真实光学多元件预设**（`preset`）：
  - `0`: 105mm 经典 / Classic 105mm
  - `1`: 变形宽银幕蓝 / Anamorphic Blue
  - `2`: 星芒滤镜 / Star Filter
  - `3`: 烈日耀斑 / Bright Sunburst
  - `4`: 科幻光环 / Sci-Fi Ring
  - `5`: 金色圣光 / Golden Sacred
- **核心光学参数**（API 2，共 15 个控件 / 19 个 flat `f64`）：
  - 主控：`preset`、`position`（画布/缓冲坐标）、`brightness`、`scale`、`angle`、`color`
  - 光学元件：`star_spikes`（星芒强度倍率）、`spike_count`（`0`=预设自动 / `1..24` 覆盖）、`chroma_fan_intensity`（彩虹棱镜扇光弧）、`ring_halo_intensity`（光谱衍射光环）、`ghost_intensity`（多元件鬼影光斑链）、`chromatic_spread`（R/G/B 色散分离）
  - 边缘与输出：`edge_fade`（光源靠近/离开画面边缘的遮挡衰减）、`render_mode`（叠加到原图 / 透明背景 Unmult / 黑底独立输出）、`mix`（`0%` 位级恒等）
- **画布扩展与透明合成安全**：支持 `padding: true`（按缩放动态扩展并合理封顶）；在透明模式及透明像素叠加下基于峰值亮度导出 premultiplied unmult alpha，确保 EffectCraft `over` 合成器完整保留光晕 RGB。
- **双语本地化**：遵循 `MOS Suite` `mos-suite.json` 与 `MOS_LANG` / `MOS_NAMES_LANG` / `MOS_PARAMS_LANG` 环境变量约定。

## 目录结构

```text
mos_光工厂/
  helper/
    Cargo.toml
    Cargo.lock
    src/
      engine.rs     纯 Rust 光学渲染核心与单元测试
      presets.rs    6 款多元件光学镜头预设定义
      manifest.rs   API 2 清单与 flat 参数解析
      lang.rs       中英双语本地化加载
      i18n.json     双语文本表
      main.rs       Helper Protocol v1 协议壳
  tools/
    test_helper.py  协议、预设、功能对比、1080p 基准与 effectcraft-cli 端到端测试
  tests/            样例输出目录（tests/out/ 已 gitignore）
```

## 构建与测试

```bash
cargo test --manifest-path helper/Cargo.toml --offline
cargo build --release --manifest-path helper/Cargo.toml --offline
mkdir -p dist && cp helper/target/release/effectcraft-helper-mos-lightfactory dist/
python3 tools/test_helper.py dist/effectcraft-helper-mos-lightfactory
```
