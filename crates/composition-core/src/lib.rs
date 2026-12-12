#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;

const MAX_NODES: usize = 1_024;

pub type NodeId = u64;

pub fn default_blur_radius() -> f32 { 2.0 }
pub fn default_writer_roi_rows() -> u32 { 16 }
pub fn default_writer_force_resolution() -> bool { true }
pub fn default_generator_width() -> u32 { 1920 }
pub fn default_generator_height() -> u32 { 1080 }
pub fn default_curve_segment_length_px() -> f64 { 2.0 }
pub fn default_curve_deviation_px() -> f64 { 0.25 }
pub fn default_checkerboard_cell_size() -> f32 { 64.0 }
pub fn default_fit_background() -> [f32; 4] { [0.0, 0.0, 0.0, 0.0] }

#[deprecated(note = "A fixed composition-core compatibility marker; use composecraft_runtime::SOURCE_REVISION for the actual embedded runtime revision") ]
pub const SOURCE_REVISION: &str = "CRAFT-COMPOSITOR-CORE-R59";

mod binding;
pub use binding::{AnimSpline, CurveExtrapolation, bindable, context_value, coerce_parameter};
mod raster;
mod onscreen;
mod spatial;
pub use spatial::{TransformTargets, Matrix3, matrix_multiply, matrix_from_basis, pan_matrix, matrix_inverse, matrix_point, four_points_matrix, transform_drag, TransformDragMode};
mod color_ops;
mod drawing;
mod patterns;
pub use patterns::{PatternSettings, FieldVectorMode, available_pattern_presets, find_pattern};
pub use craft_nurbs::CurveFile;
/// The stable, human-readable selector for an authored native CurveFile.
/// Geometry records referenced only by Debris are not separate selectable objects.
pub fn native_curve_name(file: &CurveFile) -> &str {
    file.curves.iter().find(|record| record.id == file.root).map(|record| record.name.as_str()).unwrap_or("")
}

pub fn select_native_curves(files: &[CurveFile], excluded: &[String]) -> Vec<CurveFile> {
    files.iter().filter(|file| !excluded.iter().any(|name| name == native_curve_name(file))).cloned().collect()
}

pub use drawing::{PolyCurveLayer, parse_polycurve_bundle_json, polycurve_canvas_proxy, polycurve_root_matrix, encode_polycurve_bundle_json, GeneratorOptions, ShapeMode, RampMode, RampVertex, RampData, PolyData, PolyVertex, CurveMode, CurveSource, SplineData, SplineDomain, ColorStroke, ColorMode, Domain, Profile, StrokeJoin, StrokeCap, gradient_color, gradient_stops, RampOutput, CurveInsertion, curve_insertion, conical_position, ramp_stops, ramp_color, seed_conical_vertices};
pub use color_ops::{raster_mix_pixel, channel_math_pixel, color_correct_pixel, color_correct_pixel_masked, grade_pixel, grade_pixel_masked, mask_value, merge_pixel};
pub use raster::{AlphaMode, RasterFormat, RasterInfo, SampleFormat};
pub use onscreen::{ofx_hidden_parameters, parse_ofx_controls, OnscreenControl, OnscreenControlKind, OnscreenGizmo, OnscreenGizmoLayer, OnscreenGizmoShape};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryMode {
    Hold,
    Loop,
    Bounce,
    Black,
    Error,
}

/// Which straight-alpha raster component drives a Grade / ColorCorrect mask.
/// Luma uses linear-light Rec.709 coefficients; RGB samples are unpremultiplied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskChannel {
    #[default]
    Luma,
    Red,
    Green,
    Blue,
    Alpha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeOperation {
    Over,
    OnTop,
    Transient,
    Behind,
    Plus,
    Multiply,
    Screen,
    Difference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelMathMode {
    A,
    B,
    Add,
    Multiply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MergeFormatSource {
    A,
    #[default]
    B,
}

impl MergeFormatSource {
    pub fn input_index(self) -> usize {
        match self { Self::A => 0, Self::B => 1 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AlphaMultiplyMode { #[default] Premultiply, Unpremultiply }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SymmetryMode { #[default] Mirror, Central }

fn default_shuffle() -> String { "RGBA".into() }
fn default_push_max_frames() -> usize { 8 }
fn default_pull_offset() -> u32 { 1 }
fn default_transform_basis() -> [[f32; 2]; 3] { [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]] }
fn default_transform_pivot() -> [f32; 2] { [0.5, 0.5] }
fn default_four_points() -> [[f32; 2]; 4] { [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] }
fn valid_point_selector(name: &str) -> bool {
    name.len() <= 256 && name.trim() == name && !name.chars().any(char::is_control)
}
fn all_empty_point_names(names: &[String; 4]) -> bool { names.iter().all(String::is_empty) }

fn default_symmetry_center() -> [f32; 2] { [0.5, 0.5] }
fn default_symmetry_axis() -> [f32; 2] { [0.5, 0.0] }
fn default_symmetry_sides() -> u32 { 6 }
fn default_line_start() -> [f32; 2] { [100.0, 100.0] }
fn default_line_end() -> [f32; 2] { [500.0, 100.0] }
fn default_line_segments() -> [bool; 3] { [false, true, false] }
fn default_line_width() -> f32 { 4.0 }
fn default_line_color() -> [f32; 4] { [1.0, 1.0, 1.0, 1.0] }
fn default_line_opacity() -> Profile { Profile { points: vec![[0.0, 1.0], [1.0, 1.0]] } }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    Fit,
    Fill,
    Unscaled,
    #[serde(rename = "vfit", alias = "v_fit")]
    VFit,
    #[serde(rename = "hfit", alias = "h_fit")]
    HFit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitAlign {
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitBorderMode {
    Color,
    Clamp,
    Periodic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterpolationMode {
    NearestPoint,
    Bilinear,
    Bicubic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleEmitterSource { Point, Curve, Raster }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleDensity { Alpha, Luminance }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleRenderMode { Points, Circles, Streaks }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleAttribute { Position, Velocity, Acceleration, Color, Mass, Size, Lifetime }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleSampleChannel { Rgba, Red, Green, Blue, Alpha, Luminance }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleModifyOperation { Add, Subtract, Multiply, Divide, Replace }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedPoint {
    pub name: String,
    pub position: [f32; 2],
    #[serde(default = "default_point_color")]
    pub rgba: [f32; 4],
}
fn default_point_color() -> [f32; 4] { [1.0; 4] }


fn default_data_merge_inputs() -> usize { 2 }
fn default_color_pivot() -> f32 { 0.18 }
fn default_color_zone_gain() -> [f32; 3] { [1.0; 3] }
fn default_color_saturation() -> f32 { 1.0 }
fn default_enabled() -> bool { true }
fn default_particle_width() -> u32 { 1920 }
fn default_particle_height() -> u32 { 1080 }
fn default_streak_center() -> f32 { 0.5 }
fn default_streak_falloff() -> f32 { 1.0 }
fn deserialize_streak_falloff<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(deserializer)?;
    Ok(if value > 1.0 { 1.0 } else { value })
}
fn default_polycurve_blend() -> MergeOperation { MergeOperation::Over }

fn default_fit_border() -> FitBorderMode { FitBorderMode::Color }
fn default_fit_interpolation() -> InterpolationMode { InterpolationMode::Bilinear }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeOp {
    Solid { rgba: [f32; 4] },
    Blur { #[serde(default = "default_blur_radius")] radius: f32 },
    Background { rgba: [f32; 4], #[serde(default = "default_generator_width")] width: u32, #[serde(default = "default_generator_height")] height: u32 },
    Checkerboard { color_a: [f32; 4], color_b: [f32; 4], #[serde(default = "default_checkerboard_cell_size")] cell_size: f32, #[serde(default = "default_generator_width")] width: u32, #[serde(default = "default_generator_height")] height: u32 },
    Pattern { #[serde(flatten)] settings: PatternSettings },
    VectorField { #[serde(flatten)] settings: PatternSettings, #[serde(default)] mode: FieldVectorMode },
    Displace { amount: [f32; 2], #[serde(default = "default_fit_border")] border: FitBorderMode, #[serde(default = "default_fit_interpolation")] interpolation: InterpolationMode },
    Fit { mode: FitMode, align: FitAlign, border: FitBorderMode, #[serde(default = "default_fit_background")] bgcolor: [f32; 4], #[serde(default = "default_fit_interpolation")] interpolation: InterpolationMode, #[serde(default = "default_generator_width")] width: u32, #[serde(default = "default_generator_height")] height: u32 },
    Crop { x: u32, y: u32, width: u32, height: u32 },
    Shape { mode: ShapeMode, rgba: [f32; 4], corner_one: [f32; 2], corner_two: [f32; 2], #[serde(flatten)] options: GeneratorOptions },
    Ramp { mode: RampMode, gradient: RampData, #[serde(flatten)] options: GeneratorOptions },
    PolyCurve { curve: PolyData, #[serde(default)] extra_curves: Vec<PolyCurveLayer>, #[serde(default = "default_enabled")] primary_enabled: bool, #[serde(default)] primary_file_path: String, #[serde(default)] primary_file: Option<craft_nurbs::CurveFile>, #[serde(default = "default_polycurve_blend")] primary_blend: MergeOperation, #[serde(default)] curve_source: CurveSource, #[serde(default = "default_enabled")] fill_enabled: bool, #[serde(default = "default_enabled")] stroke_enabled: bool, fill: [f32; 4], stroke: [f32; 4], stroke_width: f32, join: StrokeJoin, #[serde(default)] cap: StrokeCap, #[serde(default = "default_enabled")] adaptive_sampling: bool, #[serde(default = "default_curve_segment_length_px")] max_segment_length_px: f64, #[serde(default = "default_curve_deviation_px")] max_deviation_px: f64, #[serde(flatten)] options: GeneratorOptions },
    CurveRegion { rgba: [f32; 4], feather: Profile, #[serde(flatten)] options: GeneratorOptions },
    SdfMeta { inputs: usize, weights: Vec<f64>, radius: f64, threshold: f64, detail: u16, #[serde(flatten)] options: GeneratorOptions },
    Pan { #[serde(default)] zoom_origin: [f32; 2], #[serde(default)] zoom: f32, #[serde(default)] zoom_neutral: f32, #[serde(default, rename = "move")] move_by: [f32; 2], #[serde(default)] targets: TransformTargets },
    Transform { #[serde(default = "default_transform_basis")] basis: [[f32; 2]; 3], #[serde(default = "default_transform_pivot")] rotate_pivot: [f32; 2], #[serde(default = "default_transform_pivot")] scale_pivot: [f32; 2], #[serde(default)] targets: TransformTargets },
    ParticleEmit { source: ParticleEmitterSource, source_name: String, #[serde(default)] system_name: String, rate: u32, seed: u64, speed: f32, direction: f32, spread: f32, lifetime: f32, size: f32, acceleration: [f32; 2], color: [f32; 4], transform: [[f32; 3]; 3], region: [u32; 4], density: ParticleDensity },
    ParticleSimulate { time_step: f32, substeps: u32, acceleration: [f32; 2] },
    ParticleModify { activate: bool, attribute: ParticleAttribute, channel: ParticleSampleChannel, scale: f32, operation: ParticleModifyOperation },
    DataFilter { #[serde(default)] excluded: Vec<String> },
    DataMerge { #[serde(default = "default_data_merge_inputs")] inputs: usize },
    Point { #[serde(default)] points: Vec<NamedPoint> },
    ParticleRender { mode: ParticleRenderMode, size_scale: f32, velocity_scale: f32, #[serde(default)] circle_falloff: f32, #[serde(default = "default_streak_falloff", deserialize_with = "deserialize_streak_falloff")] streak_falloff: f32, #[serde(default = "default_streak_center")] streak_center: f32, #[serde(default = "default_polycurve_blend")] operation: MergeOperation, #[serde(default = "default_enabled")] apply_to_input: bool, #[serde(default = "default_particle_width")] fallback_width: u32, #[serde(default = "default_particle_height")] fallback_height: u32 },
    ImageInput,
    /// Named application-host source with independent combined/raster/curve outputs.
    ExternalSource { #[serde(default, skip_serializing_if = "Vec::is_empty")] excluded: Vec<String> },
    /// Select named native CurveFile bundles from an upstream curves channel.
    CurveSelect { #[serde(default, skip_serializing_if = "Vec::is_empty")] excluded: Vec<String> },
    Read { filename: String, first_frame: i32, last_frame: i32, before: BoundaryMode, after: BoundaryMode },
    Exposure { stops: f32 },
    AnimCurve { time: f64, splines: Vec<AnimSpline> },
    Invert,
    Grade {
        black_point: [f32; 3], white_point: [f32; 3], lift: [f32; 3], gain: [f32; 3],
        multiply: [f32; 3], offset: [f32; 3], gamma: [f32; 3],
        clamp_black: bool, clamp_white: bool, mix: f32,
        #[serde(default)] mask_channel: MaskChannel, #[serde(default)] mask_invert: bool,
    },
    ColorCorrect {
        saturation: f32, contrast: f32, gamma: f32, gain: f32, offset: f32, mix: f32,
        #[serde(default = "default_color_pivot")] pivot: f32,
        #[serde(default)] temperature: f32, #[serde(default)] tint: f32,
        #[serde(default = "default_color_zone_gain")] shadows: [f32; 3],
        #[serde(default = "default_color_zone_gain")] midtones: [f32; 3],
        #[serde(default = "default_color_zone_gain")] highlights: [f32; 3],
        #[serde(default = "default_color_saturation")] shadows_saturation: f32,
        #[serde(default = "default_color_saturation")] midtones_saturation: f32,
        #[serde(default = "default_color_saturation")] highlights_saturation: f32,
        #[serde(default)] mask_channel: MaskChannel, #[serde(default)] mask_invert: bool,
    },
    Over,
    Merge { operation: MergeOperation, mix: f32, #[serde(default)] format_source: MergeFormatSource, #[serde(default)] swap: bool },
    ChannelMath { modes: [ChannelMathMode; 4], #[serde(default)] mask_channel: MaskChannel, #[serde(default)] mask_invert: bool },
    RasterMix { mix: f32, #[serde(default)] mask_channel: MaskChannel, #[serde(default)] mask_invert: bool },
    ChannelShuffle { #[serde(default = "default_shuffle")] shuffle: String },
    AlphaMult { #[serde(default)] mode: AlphaMultiplyMode },
    Flip { #[serde(default)] horizontal: bool, #[serde(default)] vertical: bool },
    FourPoints { #[serde(default = "default_four_points")] corners: [[f32; 2]; 4], #[serde(default, skip_serializing_if = "all_empty_point_names")] corner_names: [String; 4] },
    Symmetry { #[serde(default)] mode: SymmetryMode, #[serde(default = "default_symmetry_center")] center: [f32; 2], #[serde(default, skip_serializing_if = "String::is_empty")] center_name: String, #[serde(default = "default_symmetry_axis")] axis: [f32; 2], #[serde(default, skip_serializing_if = "String::is_empty")] axis_name: String, #[serde(default = "default_symmetry_sides")] sides: u32, #[serde(default)] sway: bool, #[serde(default)] source_left: bool },
    Line { #[serde(default = "default_line_start")] first: [f32; 2], #[serde(default, skip_serializing_if = "String::is_empty")] first_name: String, #[serde(default = "default_line_end")] second: [f32; 2], #[serde(default, skip_serializing_if = "String::is_empty")] second_name: String, #[serde(default = "default_line_segments")] segments: [bool; 3], #[serde(default = "default_line_width")] width: f32, #[serde(default = "default_line_color")] rgba: [f32; 4], #[serde(default = "default_polycurve_blend")] operation: MergeOperation, #[serde(default)] cap: StrokeCap, #[serde(default = "default_line_opacity")] opacity: Profile },
    /// Retains incoming packet channels for each evaluated frame, bounded in memory.
    Push { #[serde(default = "default_push_max_frames")] max_frames: usize, #[serde(default)] fallback_frame: Option<i32> },
    /// Reads a named Push at `frame - offset` without scheduling its source.
    Pull { #[serde(default)] source: String, #[serde(default = "default_pull_offset")] offset: u32 },
    Viewer,
    Output,
    Write { filename: String, first_frame: i32, last_frame: i32, frame_increment: u32, #[serde(default)] renderable: bool, #[serde(default)] format: Option<RasterFormat>, #[serde(default = "default_writer_force_resolution")] force_resolution: bool, #[serde(default = "default_writer_roi_rows")] roi_rows: u32, #[serde(default)] delay: u64, #[serde(default = "default_fit_border")] border: FitBorderMode, #[serde(default = "default_fit_interpolation")] interpolation: InterpolationMode },
    Placeholder { inputs: usize, outputs: usize },
    Container { inputs: usize, outputs: usize, content: serde_json::Value },
    ContainerInput { index: usize },
    ContainerOutput { index: usize },
    Ofx { plugin_identifier: String, plugin_path: String, inputs: usize, #[serde(default)] input_names: Vec<String>, #[serde(default)] parameter_layout: Vec<OfxParameterLayout>, #[serde(default)] parameters: std::collections::BTreeMap<String, serde_json::Value>, #[serde(default, skip_serializing_if = "String::is_empty")] controls_description: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfxParameterLayout {
    pub name: String,
    pub parameter_type: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choice_options: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choice_order: Vec<i32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_children: Vec<String>,
}

pub fn new_container_operation() -> NodeOp {
    let mut graph = Graph::new();
    let input = graph.add(NodeOp::ContainerInput { index: 0 }, "Input 1").expect("valid container input");
    let output = graph.add(NodeOp::ContainerOutput { index: 0 }, "Output 1").expect("valid container output");
    graph.connect(input, output, 0).expect("valid initial container connection");
    NodeOp::Container { inputs: 1, outputs: 1, content: serde_json::json!({ "graph": graph }) }
}

impl NodeOp {
    pub fn input_name(&self, index: usize) -> String {
        if let Self::Ofx { input_names, .. } = self {
            if let Some(name) = input_names.get(index).filter(|name| !name.trim().is_empty()) { return name.clone(); }
        }
        if let Self::Container { content, .. } = self {
            if let Ok(graph) = Graph::from_container_content(content) {
                if let Some(name) = graph.nodes().iter().find(|node| matches!(node.op, Self::ContainerInput { index: slot } if slot == index)).map(|node| node.name.as_str()) { return name.to_owned(); }
            }
        }
        if matches!(self, Self::ParticleEmit { .. }) { return match index { 0 => "Particle system / source".into(), 1 => "Geometry source (optional)".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::ParticleRender { .. }) { return match index { 0 => "Particles / source".into(), 1 => "Background raster (optional)".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::ParticleModify { .. }) { return match index { 0 => "Particles".into(), 1 => "Sample raster".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::ParticleSimulate { .. }) { return "Source".into(); }
        if matches!(self, Self::DataMerge { .. }) { return format!("Input {}", index + 1); }
        if matches!(self, Self::Push { .. }) { return match index { 0 => "Source".into(), 1 => "Fallback".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::Displace { .. }) { return match index { 0 => "Source".into(), 1 => "Vector Field".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::ChannelMath { .. } | Self::RasterMix { .. }) { return match index { 0 => "A".into(), 1 => "B".into(), 2 => "Mask".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::Grade { .. } | Self::ColorCorrect { .. }) { return match index { 0 => "Source".into(), 1 => "Mask".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::PolyCurve { .. }) { return match index { 0 => "Source".into(), 1 => "Raster".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::CurveRegion { .. }) { return match index { 0 => "Outer".into(), 1 => "Inner".into(), _ => format!("Input {}", index + 1) }; }
        if matches!(self, Self::SdfMeta { .. }) { return format!("Curve {}", index + 1); }
        if self.input_count() == 1 { return "Source".into(); }
        if matches!(self, Self::Merge { .. } | Self::Over | Self::Fit { .. }) {
            return match index { 0 => "A".into(), 1 => "B".into(), _ => format!("Input {}", index + 1) };
        }
        format!("Input {}", index + 1)
    }

    pub fn grade_default() -> Self {
        Self::Grade {
            black_point: [0.0; 3], white_point: [1.0; 3], lift: [0.0; 3], gain: [1.0; 3],
            multiply: [1.0; 3], offset: [0.0; 3], gamma: [1.0; 3],
            clamp_black: true, clamp_white: false, mix: 1.0,
            mask_channel: MaskChannel::Luma, mask_invert: false,
        }
    }

    pub fn merge_default() -> Self {
        Self::Merge { operation: MergeOperation::Over, mix: 1.0, format_source: MergeFormatSource::B, swap: false }
    }

    pub fn curve_select_default() -> Self { Self::CurveSelect { excluded: Vec::new() } }
    pub fn particle_emit_default() -> Self { Self::ParticleEmit { source: ParticleEmitterSource::Point, source_name: String::new(), system_name: String::new(), rate: 16, seed: 1, speed: 3.0, direction: 0.0, spread: std::f32::consts::FRAC_PI_4, lifetime: 48.0, size: 3.0, acceleration: [0.0, 0.0], color: [1.0, 1.0, 1.0, 1.0], transform: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], region: [0, 0, 64, 64], density: ParticleDensity::Alpha } }
    pub fn particle_modify_default() -> Self { Self::ParticleModify { activate: true, attribute: ParticleAttribute::Velocity, channel: ParticleSampleChannel::Rgba, scale: 1.0, operation: ParticleModifyOperation::Add } }
    pub fn particle_simulate_default() -> Self { Self::ParticleSimulate { time_step: 1.0, substeps: 1, acceleration: [0.0, 0.0] } }
    pub fn data_filter_default() -> Self { Self::DataFilter { excluded: Vec::new() } }
    pub fn data_merge_default() -> Self { Self::DataMerge { inputs: 2 } }
    pub fn point_default() -> Self { Self::Point { points: vec![NamedPoint { name: "point".into(), position: [0.0; 2], rgba: [1.0; 4] }] } }
    pub fn particle_render_default() -> Self { Self::ParticleRender { mode: ParticleRenderMode::Circles, size_scale: 1.0, velocity_scale: 1.0, circle_falloff: 1.0, streak_falloff: 1.0, streak_center: 0.5, operation: MergeOperation::Over, apply_to_input: true, fallback_width: 1920, fallback_height: 1080 } }


    pub fn raster_mix_default() -> Self { Self::RasterMix { mix: 0.5, mask_channel: MaskChannel::Luma, mask_invert: false } }

    pub fn push_default() -> Self { Self::Push { max_frames: default_push_max_frames(), fallback_frame: None } }
    pub fn pull_default() -> Self { Self::Pull { source: String::new(), offset: default_pull_offset() } }
    pub fn channel_shuffle_default() -> Self { Self::ChannelShuffle { shuffle: default_shuffle() } }
    pub fn alpha_mult_default() -> Self { Self::AlphaMult { mode: AlphaMultiplyMode::default() } }
    pub fn flip_default() -> Self { Self::Flip { horizontal: true, vertical: false } }
    pub fn four_points_default() -> Self { Self::FourPoints { corners: default_four_points(), corner_names: Default::default() } }
    pub fn symmetry_default() -> Self { Self::Symmetry { mode: SymmetryMode::default(), center: default_symmetry_center(), center_name: String::new(), axis: default_symmetry_axis(), axis_name: String::new(), sides: default_symmetry_sides(), sway: false, source_left: true } }
    pub fn line_default() -> Self { Self::Line { first: default_line_start(), first_name: String::new(), second: default_line_end(), second_name: String::new(), segments: default_line_segments(), width: default_line_width(), rgba: default_line_color(), operation: MergeOperation::Over, cap: StrokeCap::Butt, opacity: default_line_opacity() } }

    pub fn channel_math_default() -> Self {
        Self::ChannelMath { modes: [ChannelMathMode::A; 4], mask_channel: MaskChannel::Luma, mask_invert: false }
    }

    pub fn color_correct_default() -> Self {
        Self::ColorCorrect { saturation: 1.0, contrast: 1.0, gamma: 1.0, gain: 1.0, offset: 0.0, mix: 1.0,
            pivot: default_color_pivot(), temperature: 0.0, tint: 0.0,
            shadows: [1.0; 3], midtones: [1.0; 3], highlights: [1.0; 3],
            shadows_saturation: 1.0, midtones_saturation: 1.0, highlights_saturation: 1.0,
            mask_channel: MaskChannel::Luma, mask_invert: false }
    }

    pub fn fit_default() -> Self {
        Self::Fit {
            mode: FitMode::Fit,
            align: FitAlign::Center,
            border: FitBorderMode::Color,
            bgcolor: default_fit_background(),
            interpolation: default_fit_interpolation(),
            width: default_generator_width(),
            height: default_generator_height(),
        }
    }

    pub fn generator_options(&self) -> Option<&GeneratorOptions> {
        match self { Self::Shape { options, .. } | Self::Ramp { options, .. } | Self::PolyCurve { options, .. } | Self::CurveRegion { options, .. } | Self::SdfMeta { options, .. } => Some(options), _ => None }
    }

    pub fn shape_default() -> Self { Self::Shape { mode: ShapeMode::Box, rgba: [1.0; 4], corner_one: [100.0, 100.0], corner_two: [500.0, 400.0], options: GeneratorOptions::default() } }
    pub fn ramp_default() -> Self { Self::Ramp { mode: RampMode::Linear, gradient: RampData::default(), options: GeneratorOptions::default() } }
    pub fn poly_curve_default() -> Self { Self::PolyCurve { curve: PolyData::default(), extra_curves: Vec::new(), primary_enabled: true, primary_file_path: String::new(), primary_file: None, primary_blend: MergeOperation::Over, curve_source: CurveSource::Local, fill_enabled: true, stroke_enabled: true, fill: [1.0; 4], stroke: [1.0; 4], stroke_width: 2.0, join: StrokeJoin::Round, cap: StrokeCap::Butt, adaptive_sampling: true, max_segment_length_px: default_curve_segment_length_px(), max_deviation_px: default_curve_deviation_px(), options: GeneratorOptions::default() } }

    pub fn curve_region_default() -> Self { Self::CurveRegion { rgba: [1.0; 4], feather: Profile { points: vec![[0.0, 1.0], [1.0, 0.0]] }, options: GeneratorOptions { use_crop: false, apply: true, ..GeneratorOptions::default() } } }
    pub fn sdf_meta_default() -> Self { Self::SdfMeta { inputs: 2, weights: vec![1.0; 2], radius: 50.0, threshold: 0.5, detail: 128, options: GeneratorOptions { use_crop: false, apply: false, ..GeneratorOptions::default() } } }

    pub fn pattern_default() -> Self { Self::Pattern { settings: PatternSettings::default() } }
    pub fn vector_field_default() -> Self { Self::VectorField { settings: PatternSettings::default(), mode: FieldVectorMode::Independent } }
    pub fn displace_default() -> Self { Self::Displace { amount: [20.0, 20.0], border: FitBorderMode::Clamp, interpolation: InterpolationMode::Bilinear } }

    pub fn crop_default() -> Self {
        Self::Crop { x: 0, y: 0, width: 0, height: 0 }
    }

    pub fn pan_default() -> Self {
        Self::Pan { zoom_origin: [0.0, 0.0], zoom: 1.0, zoom_neutral: 1.0, move_by: [0.0, 0.0], targets: TransformTargets::default() }
    }

    pub fn transform_default() -> Self { Self::Transform { basis: default_transform_basis(), rotate_pivot: default_transform_pivot(), scale_pivot: default_transform_pivot(), targets: TransformTargets::default() } }

    pub fn onscreen_controls(&self) -> Vec<OnscreenControl> {
        match self {
            Self::Crop { .. } => vec![
                OnscreenControl { parameter: "corner_one".into(), label: String::new(), kind: OnscreenControlKind::Point, default_position: None, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Crosshair, layer: OnscreenGizmoLayer::Above }) },
                OnscreenControl { parameter: "corner_two".into(), label: String::new(), kind: OnscreenControlKind::Point, default_position: None, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Crosshair, layer: OnscreenGizmoLayer::Above }) },
            ],
            Self::FourPoints { .. } => ["Top left", "Top right", "Bottom right", "Bottom left"].iter().enumerate().map(|(index, label)| OnscreenControl {
                parameter: format!("corner_{index}"), label: (*label).into(), kind: OnscreenControlKind::Point,
                default_position: None, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Circle, layer: OnscreenGizmoLayer::Above }),
            }).collect(),
            Self::Symmetry { .. } => ["Center", "Axis point"].iter().zip(["center", "axis"]).map(|(label, parameter)| OnscreenControl {
                parameter: parameter.into(), label: (*label).into(), kind: OnscreenControlKind::Point,
                default_position: None, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Crosshair, layer: OnscreenGizmoLayer::Above }),
            }).collect(),
            Self::Line { .. } => ["First", "Second"].iter().zip(["first", "second"]).map(|(label, parameter)| OnscreenControl {
                parameter: parameter.into(), label: (*label).into(), kind: OnscreenControlKind::Point,
                default_position: None, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Circle, layer: OnscreenGizmoLayer::Above }),
            }).collect(),
            Self::Transform { .. } => ["Point 0", "Point X1", "Point Y2", "Rotate pivot", "Scale pivot"].iter().zip(["point_0", "point_1", "point_2", "rotate_pivot", "scale_pivot"]).map(|(label, parameter)| OnscreenControl { parameter: parameter.into(), label: (*label).into(), kind: OnscreenControlKind::Point, default_position: None, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Crosshair, layer: OnscreenGizmoLayer::Above }) }).collect(),
            Self::Pan { .. } => vec![
                OnscreenControl { parameter: "zoom_origin".into(), label: "Zoom Origin".into(), kind: OnscreenControlKind::Point, default_position: None, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Crosshair, layer: OnscreenGizmoLayer::Above }) },
                OnscreenControl { parameter: "move".into(), label: "Move".into(), kind: OnscreenControlKind::Point, default_position: None, gizmo: Some(OnscreenGizmo { shape: OnscreenGizmoShape::Crosshair, layer: OnscreenGizmoLayer::Above }) },
                OnscreenControl { parameter: "zoom".into(), label: "Zoom".into(), kind: OnscreenControlKind::Slider { min: -10.0, max: 10.0 }, default_position: Some([0.12, 0.12]), gizmo: None },
            ],
            Self::Ofx { parameters, controls_description, .. } => onscreen::parse_ofx_controls(controls_description, parameters).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub fn input_count(&self) -> usize {
        match self {
            Self::Pull { .. } | Self::Solid { .. } | Self::Pattern { .. } | Self::VectorField { .. } | Self::ImageInput | Self::ExternalSource { .. } | Self::Read { .. } | Self::ContainerInput { .. } | Self::AnimCurve { .. } => 0,
            Self::Background { .. } | Self::Checkerboard { .. } => 1,
            Self::ChannelMath { .. } | Self::RasterMix { .. } => 3,
            Self::DataMerge { inputs } => *inputs,
            Self::ParticleEmit { .. } | Self::ParticleModify { .. } | Self::ParticleRender { .. } | Self::Push { .. } | Self::Displace { .. } | Self::Fit { .. } | Self::Over | Self::Merge { .. } | Self::CurveRegion { .. } | Self::PolyCurve { .. } | Self::Grade { .. } | Self::ColorCorrect { .. } => 2,
            Self::Placeholder { inputs, .. } | Self::Container { inputs, .. } | Self::Ofx { inputs, .. } | Self::SdfMeta { inputs, .. } => *inputs,
            _ => 1,
        }
    }

    fn validate(&self) -> Result<(), Error> {
        if let Some(options) = self.generator_options() { options.validate().map_err(Error::Invalid)?; }
        match self {
            Self::ExternalSource { excluded } | Self::CurveSelect { excluded } | Self::DataFilter { excluded } => {
                if excluded.len() > 1024 || excluded.iter().any(|name| name.is_empty() || name.len() > 4096 || name.chars().any(char::is_control)) {
                    return Err(Error::Invalid("native curve selection exceeds limits or has invalid names".into()));
                }
            }
            Self::DataMerge { inputs } if !(2..=32).contains(inputs) => return Err(Error::Invalid("DataMerge input count must be 2..32".into())),
            Self::Point { points } => {
                let mut names = HashSet::new();
                if points.len() > 256 || points.iter().any(|point| point.name.is_empty() || point.name.chars().any(char::is_control) || !names.insert(&point.name) || point.position.iter().chain(point.rgba.iter()).any(|v| !v.is_finite())) {
                    return Err(Error::Invalid("Point requires unique names and finite positions/colors".into()));
                }
            }
            Self::Push { max_frames, .. } if !(1..=512).contains(max_frames) => {
                return Err(Error::Invalid("Push max_frames must be between 1 and 512".into()));
            }
            Self::Pull { source, offset } if source.len() > 256 || source.chars().any(char::is_control) || *offset > 1_000_000 => {
                return Err(Error::Invalid("Pull requires a short node name and an offset between 0 and 1000000".into()));
            }
            Self::ParticleEmit { source_name, system_name, rate, speed, direction, spread, lifetime, size, acceleration, color, transform, region, .. } => {
                if source_name.len() > 1024 || system_name.len() > 1024 || system_name.chars().any(char::is_control) || *rate > 100_000 || !speed.is_finite() || !direction.is_finite() || !spread.is_finite() || *spread < 0.0 || *spread > std::f32::consts::TAU || !lifetime.is_finite() || *lifetime <= 0.0 || !size.is_finite() || *size < 0.0 || acceleration.iter().chain(color.iter()).chain(transform.iter().flatten()).any(|v| !v.is_finite()) || region[2] == 0 || region[3] == 0 || region[2] > 256 || region[3] > 256 { return Err(Error::Invalid("invalid particle emitter parameters".into())); }
            }
            Self::ParticleModify { scale, .. } if !scale.is_finite() => return Err(Error::Invalid("invalid particle sample scale".into())),
            Self::ParticleSimulate { time_step, substeps, acceleration } => {
                if !time_step.is_finite() || *time_step < 0.0 || *time_step > 1_000.0 || !(1..=128).contains(substeps) || acceleration.iter().any(|v| !v.is_finite()) { return Err(Error::Invalid("invalid particle simulation parameters".into())); }
            }
            Self::ParticleRender { size_scale, velocity_scale, circle_falloff, streak_falloff, streak_center, fallback_width, fallback_height, .. } => {
                if !size_scale.is_finite() || !velocity_scale.is_finite() || !(0.0..=1000.0).contains(size_scale) || !(0.0..=1000.0).contains(velocity_scale) { return Err(Error::Invalid("invalid particle render scales".into())); }
                if !circle_falloff.is_finite() || !(0.0..=1.0).contains(circle_falloff) || !streak_falloff.is_finite() || !(0.0..=1.0).contains(streak_falloff) || !streak_center.is_finite() || !(0.0..=1.0).contains(streak_center) { return Err(Error::Invalid("invalid particle falloff or velocity stroke peak".into())); }
                if !(1..=32768).contains(fallback_width) || !(1..=32768).contains(fallback_height) { return Err(Error::Invalid("invalid particle render fallback size".into())); }
            }
            Self::ChannelShuffle { shuffle } => {
                if shuffle.is_empty() || shuffle.len() > 4 || !shuffle.bytes().all(|ch| matches!(ch, b'R' | b'G' | b'B' | b'A' | b'0' | b'1')) { return Err(Error::Invalid("ChannelShuffle requires 1-4 symbols from RGBA01".into())); }
            }
            Self::FourPoints { corners, corner_names } => {
                if corner_names.iter().any(|name| !valid_point_selector(name)) { return Err(Error::Invalid("invalid 4Points point selector".into())); }
                if corners.iter().flatten().any(|v| !v.is_finite() || v.abs() > 64.0) { return Err(Error::Invalid("4Points corners must have finite normalized coordinates".into())); }
            }
            Self::Symmetry { center, axis, center_name, axis_name, sides, .. } => {
                if !valid_point_selector(center_name) || !valid_point_selector(axis_name) { return Err(Error::Invalid("invalid Symmetry point selector".into())); }
                if center.iter().chain(axis.iter()).any(|v| !v.is_finite() || v.abs() > 64.0) || !(2..=128).contains(sides) || (center[0] - axis[0]).abs() + (center[1] - axis[1]).abs() < 1e-6 { return Err(Error::Invalid("invalid Symmetry center, axis or sides".into())); }
            }
            Self::Line { first, second, first_name, second_name, width, rgba, opacity, .. } => {
                if !valid_point_selector(first_name) || !valid_point_selector(second_name) { return Err(Error::Invalid("invalid Line point selector".into())); }
                if first.iter().chain(second.iter()).any(|v| !v.is_finite() || v.abs() > 1e7) || !width.is_finite() || !(0.01..=32768.0).contains(width) || !rgba.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) || !opacity.valid(0.0, 1.0) { return Err(Error::Invalid("invalid Line points, width, color or opacity profile".into())); }
            }
            Self::Pattern { settings } | Self::VectorField { settings, .. } => settings.validate().map_err(Error::Invalid)?,
            Self::Displace { amount, .. } => {
                if amount.iter().any(|value| !value.is_finite() || value.abs() > 512.0) {
                    return Err(Error::Invalid("Displace amounts must be finite within +/-512 image pixels".into()));
                }
            }
            Self::AnimCurve { time, splines } => {
                let mut names = HashSet::new();
                if !time.is_finite() || splines.len() > 256 || splines.iter().any(|s| !s.valid() || !names.insert(&s.name)) { return Err(Error::Invalid("invalid AnimCurve splines".into())); }
            }
            Self::Shape { rgba, corner_one, corner_two, .. } => { drawing::validate_color(*rgba).map_err(Error::Invalid)?; drawing::validate_point(*corner_one).map_err(Error::Invalid)?; drawing::validate_point(*corner_two).map_err(Error::Invalid)?; }
            Self::Ramp { gradient, .. } => gradient.validate().map_err(Error::Invalid)?,
            Self::PolyCurve { curve, extra_curves, primary_file, fill, stroke, stroke_width, max_segment_length_px, max_deviation_px, .. } => { if extra_curves.len() > 1023 { return Err(Error::Invalid("too many PolyCurve blocks".into())); } for block in extra_curves { block.validate().map_err(Error::Invalid)?; } if let Some(file) = primary_file { file.validate().map_err(|e| Error::Invalid(e.to_string()))?; } craft_nurbs::SamplingOptions { max_segment_length_px: *max_segment_length_px, max_deviation_px: *max_deviation_px }.validate().map_err(|error| Error::Invalid(error.to_string()))?; curve.validate().map_err(Error::Invalid)?; drawing::validate_color(*fill).map_err(Error::Invalid)?; drawing::validate_color(*stroke).map_err(Error::Invalid)?; if !stroke_width.is_finite() || !(0.0..=32768.0).contains(stroke_width) { return Err(Error::Invalid("invalid PolyCurve stroke width".into())); } }
            Self::CurveRegion { rgba, feather, .. } => { drawing::validate_color(*rgba).map_err(Error::Invalid)?; if !feather.valid(0.0, 1.0) { return Err(Error::Invalid("invalid Region feather profile".into())); } }
            Self::SdfMeta { inputs, weights, radius, threshold, detail, .. } => { if !(1..=64).contains(inputs) || weights.len() != *inputs || weights.iter().any(|w| !w.is_finite() || w.abs() > 16.0) || !(0.01..=1e6).contains(radius) || !(0.01..=16.0).contains(threshold) || !(32..=256).contains(detail) { return Err(Error::Invalid("invalid SDF Meta inputs, weights, radius, threshold or detail".into())); } }
            Self::Blur { radius } => { if !radius.is_finite() || !(0.0..=32.0).contains(radius) { return Err(Error::Invalid("Blur radius must be between 0 and 32 pixels".into())); } }
            Self::Solid { rgba } => {
                if rgba.iter().any(|v| !v.is_finite()) || !(0.0..=1.0).contains(&rgba[3]) {
                    return Err(Error::Invalid("solid RGBA must be finite and alpha in [0, 1]".into()));
                }
            }
            Self::Background { rgba, width, height } => {
                if rgba.iter().any(|v| !v.is_finite()) || !(0.0..=1.0).contains(&rgba[3]) || *width == 0 || *height == 0 {
                    return Err(Error::Invalid("background requires finite RGBA, alpha in [0, 1], width > 0, height > 0".into()));
                }
            }
            Self::Checkerboard { color_a, color_b, cell_size, width, height } => {
                if color_a.iter().any(|v| !v.is_finite()) || color_b.iter().any(|v| !v.is_finite()) || !(0.0..=1.0).contains(&color_a[3]) || !(0.0..=1.0).contains(&color_b[3]) || !cell_size.is_finite() || *cell_size <= 0.0 || *width == 0 || *height == 0 {
                    return Err(Error::Invalid("checkerboard requires finite colors, alpha in [0, 1], cell size > 0, width > 0, height > 0".into()));
                }
            }
            Self::Fit { bgcolor, width, height, .. } => {
                if bgcolor.iter().any(|v| !v.is_finite()) || !(0.0..=1.0).contains(&bgcolor[3]) || *width == 0 || *height == 0 {
                    return Err(Error::Invalid("fit requires finite background color, alpha in [0, 1], width > 0, height > 0".into()));
                }
            }
            Self::Crop { x, y, width, height } if *x > 32768 || *y > 32768 || *width > 32768 || *height > 32768 => {
                return Err(Error::Invalid("Crop coordinates and sizes must be within 0..32768".into()));
            }
            Self::Transform { basis, rotate_pivot, scale_pivot, targets } => {
                if basis.iter().flatten().chain(rotate_pivot).chain(scale_pivot).any(|v| !v.is_finite() || v.abs() > 64.0) || !targets.valid() { return Err(Error::Invalid("Transform requires finite normalized controls and valid channel selection".into())); }
            }
            Self::Pan { zoom_origin, zoom, zoom_neutral, move_by, targets } => {
                if !targets.valid() || !(-10.0..=10.0).contains(zoom) || ![0.0, 1.0].contains(zoom_neutral) || !zoom.is_finite() || zoom_origin.iter().chain(move_by.iter()).any(|value| !value.is_finite()) {
                    return Err(Error::Invalid("Pan requires finite coordinates, zoom within [-10, 10], and a supported zoom neutral".into()));
                }
            }
            Self::Read { first_frame, last_frame, .. } if last_frame < first_frame => {
                return Err(Error::Invalid("Read last frame precedes first frame".into()));
            }
            Self::Write { first_frame, last_frame, frame_increment, .. } if last_frame < first_frame || *frame_increment == 0 => {
                return Err(Error::Invalid("Write requires an ordered frame range and positive frame increment".into()));
            }
            Self::Write { roi_rows, .. } if *roi_rows == 0 || *roi_rows > 256 => {
                return Err(Error::Invalid("Write ROI height must be within 1..256".into()));
            }
            Self::Write { delay, .. } if *delay > 60_000 => {
                return Err(Error::Invalid("Write experimental delay must be within 0..60000 ms".into()));
            }
            Self::Write { format: Some(format), .. } => {
                format.validate().map_err(Error::Invalid)?;
            }
            Self::Exposure { stops } if !stops.is_finite() || !(-32.0..=32.0).contains(stops) => {
                return Err(Error::Invalid("exposure must be finite and in [-32, 32]".into()));
            }
            Self::RasterMix { mix, .. } if !mix.is_finite() || !(0.0..=1.0).contains(mix) => {
                return Err(Error::Invalid("RasterMix mix must be in [0, 1]".into()));
            }
            Self::Merge { mix, .. } if !mix.is_finite() || !(0.0..=1.0).contains(mix) => {
                return Err(Error::Invalid("Merge mix must be in [0, 1]".into()));
            }
            Self::Grade { black_point, white_point, lift, gain, multiply, offset, gamma, mix, .. } => {
                if [black_point, white_point, lift, gain, multiply, offset, gamma].iter().any(|values| values.iter().any(|v| !v.is_finite())) || gamma.iter().any(|v| *v <= 0.0) || !mix.is_finite() || !(0.0..=1.0).contains(mix) {
                    return Err(Error::Invalid("Grade parameters must be finite, gamma positive, mix in [0, 1]".into()));
                }
            }
            Self::Container { inputs, outputs, .. } if *inputs > 64 || *outputs == 0 || *outputs > 64 => {
                return Err(Error::Invalid("Container socket counts must be within 0..64 inputs and 1..64 outputs".into()));
            }
            Self::ContainerInput { index } | Self::ContainerOutput { index } if *index >= 64 => {
                return Err(Error::Invalid("Container boundary index must be below 64".into()));
            }
            Self::Placeholder { inputs, outputs } if *inputs > 64 || *outputs == 0 || *outputs > 64 => {
                return Err(Error::Invalid("Placeholder exceeds supported socket limits".into()));
            }
            Self::Ofx { plugin_identifier, plugin_path, inputs, .. } if plugin_identifier.is_empty() || plugin_path.is_empty() || *inputs > 64 => {
                return Err(Error::Invalid("invalid OFX plugin description".into()));
            }
            Self::ColorCorrect { saturation, contrast, gamma, gain, offset, mix, pivot, temperature, tint,
                shadows, midtones, highlights, shadows_saturation, midtones_saturation, highlights_saturation, .. } => {
                if [saturation, contrast, gamma, gain, offset, mix, pivot, temperature, tint,
                    shadows_saturation, midtones_saturation, highlights_saturation].iter().any(|v| !v.is_finite())
                    || [shadows, midtones, highlights].iter().any(|rgb| rgb.iter().any(|v| !v.is_finite()))
                    || *gamma <= 0.0 || *contrast <= 0.0 || *pivot <= 0.0 || !(0.0..=1.0).contains(mix)
                    || *shadows_saturation < 0.0 || *midtones_saturation < 0.0 || *highlights_saturation < 0.0 {
                    return Err(Error::Invalid("ColorCorrect requires finite values, positive gamma/contrast/pivot, non-negative zonal saturation and mix in [0, 1]".into()));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutputKind {
    #[default]
    RgbaImage,
    Image,
    Scalar,
    Geometry,
    Metadata,
    Curve,
    Ramp,
    Point,
    Matrix,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OutputPort {
    pub name: String,
    #[serde(default)]
    pub kind: OutputKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReferenceOrigin {
    pub path: String,
    pub namespace: String,
    pub source_node_id: NodeId,
}

fn ensure_drawing_output(op: &NodeOp, outputs: &mut Vec<OutputPort>) {
    if matches!(op, NodeOp::DataFilter { .. } | NodeOp::DataMerge { .. } | NodeOp::Point { .. }) {
        *outputs = vec![OutputPort { name: "data".into(), kind: OutputKind::Image }];
        return;
    }
    if matches!(op, NodeOp::ParticleEmit { .. } | NodeOp::ParticleSimulate { .. } | NodeOp::ParticleModify { .. }) {
        *outputs = vec![OutputPort { name: "particles".into(), kind: OutputKind::Geometry }];
        return;
    }
    if matches!(op, NodeOp::ParticleRender { .. }) {
        *outputs = vec![OutputPort { name: "raster".into(), kind: OutputKind::RgbaImage }];
        return;
    }

    if matches!(op, NodeOp::CurveSelect { .. }) {
        *outputs = vec![OutputPort { name: "Curves".into(), kind: OutputKind::Curve }];
        return;
    }
    if matches!(op, NodeOp::ExternalSource { .. }) {
        *outputs = vec![
            OutputPort { name: "Raster + Curves".into(), kind: OutputKind::Image },
            OutputPort { name: "Raster".into(), kind: OutputKind::RgbaImage },
            OutputPort { name: "Curves".into(), kind: OutputKind::Curve },
        ];
        return;
    }
    if matches!(op, NodeOp::PolyCurve { .. } | NodeOp::Ramp { .. } | NodeOp::CurveRegion { .. } | NodeOp::SdfMeta { .. }) {
        *outputs = vec![OutputPort { name: "raster".into(), kind: OutputKind::RgbaImage }];
        if matches!(op, NodeOp::PolyCurve { .. }) { outputs.push(OutputPort { name: "curve".into(), kind: OutputKind::Curve }); }
        if matches!(op, NodeOp::SdfMeta { .. }) { outputs.push(OutputPort { name: "curves".into(), kind: OutputKind::Curve }); }
    }
}


fn default_output_ports() -> Vec<OutputPort> {
    vec![OutputPort { name: "RGBA".into(), kind: OutputKind::RgbaImage }]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub color: Option<[u8; 3]>,
    #[serde(default)]
    pub disabled: bool,
    pub op: NodeOp,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub animation: std::collections::BTreeMap<String, std::collections::BTreeMap<i32, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub bindings: std::collections::BTreeMap<String, String>,
    pub inputs: Vec<Option<NodeId>>,
    #[serde(default)]
    pub input_outputs: Vec<usize>,
    #[serde(default = "default_output_ports")]
    pub outputs: Vec<OutputPort>,
    #[serde(default)]
    pub reference: Option<ReferenceOrigin>,
}

fn parameter_fields(operation: &NodeOp) -> std::collections::BTreeMap<String, serde_json::Value> {
    if let NodeOp::Ofx { parameters, .. } = operation { return parameters.clone(); }
    let Ok(serde_json::Value::Object(mut fields)) = serde_json::to_value(operation) else { return Default::default(); };
    for name in ["kind", "content", "inputs", "outputs", "plugin_identifier", "plugin_path", "input_names", "parameter_layout", "controls_description"] { fields.remove(name); }
    match operation {
        NodeOp::Ramp { gradient, .. } => {
            for (index, vertex) in std::iter::once(&gradient.start).chain(std::iter::once(&gradient.end)).chain(gradient.vertices.iter()).enumerate() {
                let i = index + 1;
                fields.insert(format!("point_{i}"), serde_json::json!(vertex.point));
                fields.insert(format!("rgba_{i}"), serde_json::json!(vertex.rgba));
            }
        }
        NodeOp::PolyCurve { curve, extra_curves, primary_enabled, fill, stroke, stroke_width, .. } => {
            for (index, (data, enabled, fill, stroke, width)) in std::iter::once((curve, *primary_enabled, *fill, *stroke, *stroke_width)).chain(extra_curves.iter().map(|block| (&block.curve, block.enabled, block.fill, block.stroke, block.stroke_width))).enumerate() {
                let i = index + 1;
                fields.insert(format!("enabled_{i}"), serde_json::json!(enabled));
                fields.insert(format!("fill_{i}"), serde_json::json!(fill));
                fields.insert(format!("stroke_{i}"), serde_json::json!(stroke));
                fields.insert(format!("stroke_width_{i}"), serde_json::json!(width));
                for (vertex_index, vertex) in data.vertices.iter().enumerate() {
                    let j = vertex_index + 1;
                    fields.insert(format!("point_{i}_{j}"), serde_json::json!(vertex.point));
                    fields.insert(format!("weight_{i}_{j}"), serde_json::json!(vertex.weight));
                    if let Some(rgba) = vertex.rgba { fields.insert(format!("rgba_{i}_{j}"), serde_json::json!(rgba)); }
                }
            }
        }
        _ => {}
    }
    fields.into_iter().collect()
}

// A synthetic parameter is an addressable projection of an existing authored
// field. It has no independent storage, so removed vertices/curve blocks also
// remove their bindings from the current parameter listing.
fn synthetic_path(operation: &NodeOp, name: &str) -> Option<Vec<String>> {
    if let NodeOp::Ramp { gradient, .. } = operation {
        let (property, number) = name.rsplit_once('_')?;
        if property != "point" && property != "rgba" { return None; }
        let index = number.parse::<usize>().ok()?.checked_sub(1)?;
        let mut path = vec!["gradient".into()];
        if index == 0 { path.push("start".into()); }
        else if index == 1 { path.push("end".into()); }
        else if index - 2 < gradient.vertices.len() { path.extend(["vertices".into(), (index - 2).to_string()]); }
        else { return None; }
        path.push(property.into());
        return Some(path);
    }
    if let NodeOp::PolyCurve { extra_curves, curve, .. } = operation {
        let segments: Vec<_> = name.split('_').collect();
        let (property, block_index, vertex_index) = match segments.as_slice() {
            ["stroke", "width", block] => ("stroke_width", block.parse::<usize>().ok()?.checked_sub(1)?, None),
            [property @ ("fill" | "stroke" | "enabled"), block] => (*property, block.parse::<usize>().ok()?.checked_sub(1)?, None),
            [property @ ("point" | "rgba" | "weight"), block, vertex] => (*property, block.parse::<usize>().ok()?.checked_sub(1)?, Some(vertex.parse::<usize>().ok()?.checked_sub(1)?)),
            _ => return None,
        };
        if block_index > extra_curves.len() { return None; }
        let mut path = if block_index == 0 { Vec::new() } else { vec!["extra_curves".into(), (block_index - 1).to_string()] };
        if let Some(vertex) = vertex_index {
            let data = if block_index == 0 { curve } else { &extra_curves[block_index - 1].curve };
            if vertex >= data.vertices.len() || (property == "rgba" && data.vertices[vertex].rgba.is_none()) { return None; }
            path.extend(["curve".into(), "vertices".into(), vertex.to_string(), property.into()]);
        } else if block_index == 0 && property == "enabled" { path.push("primary_enabled".into()); }
        else { path.push(property.into()); }
        return Some(path);
    }
    None
}

fn override_operation(operation: &NodeOp, parameters: &std::collections::BTreeMap<String, serde_json::Value>) -> Result<NodeOp, String> {
    let mut original = serde_json::to_value(operation).map_err(|error| error.to_string())?;
    for (key, value) in parameters {
        let path = synthetic_path(operation, key).unwrap_or_else(|| if matches!(operation, NodeOp::Ofx { .. }) { vec!["parameters".into(), key.clone()] } else { vec![key.clone()] });
        let mut current = &mut original;
        for segment in path {
            current = if let Ok(index) = segment.parse::<usize>() { current.get_mut(index) } else { current.get_mut(segment.as_str()) }.ok_or_else(|| format!("unknown parameter {key}"))?;
        }
        *current = value.clone();
    }
    serde_json::from_value::<NodeOp>(original).map_err(|error| error.to_string())
}

fn interpolate_parameter(left: &serde_json::Value, right: &serde_json::Value, fraction: f64) -> serde_json::Value {
    if let (Some(a), Some(b)) = (left.as_f64(), right.as_f64()) {
        let value = a + (b - a) * fraction;
        if (left.is_i64() || left.is_u64()) && (right.is_i64() || right.is_u64()) {
            return serde_json::json!(value.round() as i64);
        }
        return serde_json::json!(value);
    }
    if let (Some(a), Some(b)) = (left.as_array(), right.as_array()) {
        if a.len() == b.len() && a.iter().all(serde_json::Value::is_number) && b.iter().all(serde_json::Value::is_number) {
            return serde_json::Value::Array(a.iter().zip(b).map(|(x, y)| interpolate_parameter(x, y, fraction)).collect());
        }
    }
    left.clone()
}

impl Node {
    pub fn parameter_values_at(&self, frame: i32) -> std::collections::BTreeMap<String, serde_json::Value> {
        parameter_fields(&self.operation_at(frame))
    }

    pub fn operation_at(&self, frame: i32) -> NodeOp {
        if self.animation.is_empty() { return self.op.clone(); }
        let mut changed = std::collections::BTreeMap::new();
        for (name, keys) in &self.animation {
            if keys.is_empty() { continue; }
            let value = if let Some(value) = keys.get(&frame) { value.clone() } else {
                let previous = keys.range(..frame).next_back();
                let next = keys.range(frame..).next();
                match (previous, next) {
                    (Some((a, left)), Some((b, right))) if b > a => interpolate_parameter(left, right, (i64::from(frame) - i64::from(*a)) as f64 / (i64::from(*b) - i64::from(*a)) as f64),
                    (Some((_, left)), _) => left.clone(),
                    (_, Some((_, right))) => right.clone(),
                    _ => continue,
                }
            };
            changed.insert(name.clone(), value);
        }
        override_operation(&self.op, &changed).unwrap_or_else(|_| self.op.clone())
    }

    pub fn with_keyframe_value(&self, name: &str, value: serde_json::Value, frame: i32) -> Result<Self, String> {
        if !parameter_fields(&self.op).contains_key(name) { return Err(format!("unknown parameter {name}")); }
        let mut updated = self.clone();
        updated.animation.entry(name.to_owned()).or_default().insert(frame, value.clone());
        override_operation(&updated.op, &std::collections::BTreeMap::from([(name.to_owned(), value)]))?.validate().map_err(|error| error.to_string())?;
        Ok(updated)
    }

    pub fn with_preset_values(&self, values: &std::collections::BTreeMap<String, serde_json::Value>, frame: i32) -> Result<Self, String> {
        let available = self.parameter_values_at(frame);
        let mut updated = self.clone();
        let mut direct = std::collections::BTreeMap::new();
        for (name, value) in values {
            if !available.contains_key(name) { continue; }
            if let Some(track) = updated.animation.get_mut(name) {
                if !track.is_empty() { track.insert(frame, value.clone()); continue; }
            }
            direct.insert(name.clone(), value.clone());
        }
        let applicable = values.iter().filter(|(name, _)| available.contains_key(*name)).map(|(name, value)| (name.clone(), value.clone())).collect();
        let typed = override_operation(&self.op, &applicable)?;
        typed.validate().map_err(|error| error.to_string())?;
        updated.op = override_operation(&updated.op, &direct)?;
        updated.op.validate().map_err(|error| error.to_string())?;
        updated.operation_at(frame).validate().map_err(|error| error.to_string())?;
        Ok(updated)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetachMode {
    All,
    Outputs,
    Inputs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "GraphWire")]
pub struct Graph {
    pub version: u32,
    next_id: NodeId,
    nodes: Vec<Node>,
    #[serde(skip)]
    context_override: Option<ContextNode>,
    #[serde(default, skip_serializing_if = "ContextFields::is_empty")]
    context_fields: ContextFields,
}

#[derive(Deserialize)]
struct GraphWire { version: u32, next_id: NodeId, nodes: Vec<Node>, #[serde(default)] context_fields: ContextFields }

impl From<GraphWire> for Graph {
    fn from(mut wire: GraphWire) -> Self {
        let drawing_nodes: HashSet<NodeId> = wire.nodes.iter().filter(|node| matches!(node.op, NodeOp::Ramp { .. })).map(|node| node.id).collect();
        for node in &mut wire.nodes {
            if matches!(&node.op, NodeOp::PolyCurve { .. } | NodeOp::Grade { .. } | NodeOp::ColorCorrect { .. } | NodeOp::ParticleRender { .. }) && node.inputs.len() == 1 {
                node.inputs.push(None);
                if !node.input_outputs.is_empty() { node.input_outputs.push(0); }
            }
            ensure_drawing_output(&node.op, &mut node.outputs);
            for (slot, input) in node.inputs.iter().enumerate() {
                if input.is_some_and(|id| drawing_nodes.contains(&id)) {
                    if let Some(output) = node.input_outputs.get_mut(slot) { *output = 0; }
                }
            }
        }
        Self { version: wire.version, next_id: wire.next_id, nodes: wire.nodes, context_override: None, context_fields: wire.context_fields }
    }
}

impl Default for Graph {
    fn default() -> Self {
        Self::new()
    }
}

impl Graph {
    pub fn new() -> Self {
        Self { version: 1, next_id: 1, nodes: Vec::new(), context_override: None, context_fields: ContextFields::new() }
    }

    pub fn context_fields(&self) -> &ContextFields { &self.context_fields }

    pub fn set_context_fields(&mut self, fields: ContextFields) -> Result<(), Error> {
        ContextNode::new(0, 0.0, fields.clone()).map_err(Error::Invalid)?;
        self.context_fields = fields;
        Ok(())
    }

    pub fn set_binding(&mut self, id: NodeId, parameter: &str, binding: &str) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        if binding.trim().is_empty() { node.bindings.remove(parameter); return Ok(()); }
        if !parameter_fields(&node.op).get(parameter).is_some_and(bindable) { return Err(Error::Invalid(format!("parameter {parameter} cannot be bound"))); }
        node.bindings.insert(parameter.to_owned(), binding.trim().to_owned());
        Ok(())
    }

    pub fn context_override(&self) -> Option<&ContextNode> { self.context_override.as_ref() }

    pub fn set_context_override(&mut self, context: ContextNode) { self.context_override = Some(context); }

    pub fn clear_context_override(&mut self) { self.context_override = None; }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn add(&mut self, op: NodeOp, name: impl Into<String>) -> Result<NodeId, Error> {
        op.validate()?;
        let mut name: String = name.into();
        if name.starts_with('$') { return Err(Error::Invalid("node names cannot start with $".into())); }
        if matches!(&op, NodeOp::Push { .. }) && self.nodes.iter().any(|node| node.name == name && matches!(node.op, NodeOp::Push { .. })) {
            let stem = name.clone();
            let mut index = 2;
            while self.nodes.iter().any(|node| node.name == name && matches!(node.op, NodeOp::Push { .. })) {
                name = format!("{stem} {index}");
                index += 1;
            }
        }
        if self.nodes.len() >= MAX_NODES {
            return Err(Error::Invalid(format!("graph limit: {MAX_NODES} nodes")));
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or_else(|| Error::Invalid("node ID overflow".into()))?;
        let mut outputs = default_output_ports();
        if matches!(&op, NodeOp::Read { .. } | NodeOp::ImageInput | NodeOp::Write { .. } | NodeOp::Background { .. } | NodeOp::Checkerboard { .. } | NodeOp::Pattern { .. } | NodeOp::VectorField { .. } | NodeOp::Displace { .. } | NodeOp::Shape { .. } | NodeOp::Ramp { .. } | NodeOp::PolyCurve { .. } | NodeOp::Fit { .. } | NodeOp::Blur { .. } | NodeOp::Pan { .. } | NodeOp::Transform { .. } | NodeOp::Crop { .. } | NodeOp::Grade { .. } | NodeOp::ColorCorrect { .. } | NodeOp::Merge { .. } | NodeOp::ChannelMath { .. } | NodeOp::RasterMix { .. } | NodeOp::ChannelShuffle { .. } | NodeOp::AlphaMult { .. } | NodeOp::Flip { .. } | NodeOp::FourPoints { .. } | NodeOp::Symmetry { .. } | NodeOp::Line { .. } | NodeOp::Push { .. } | NodeOp::Pull { .. }) {
            outputs[0].name = "raster".into();
        }
        // Viewer is a terminal consumer, not a source of output ports.
        if matches!(&op, NodeOp::Viewer | NodeOp::AnimCurve { .. }) {
            outputs.clear();
        }
        if let NodeOp::Placeholder { outputs: count, .. } = &op {
            outputs.resize(*count, OutputPort { name: "Other".into(), kind: OutputKind::Image });
        }
        if let NodeOp::Container { outputs: count, content, .. } = &op {
            outputs = Self::container_output_ports(content, *count);
        }
        ensure_drawing_output(&op, &mut outputs);
        if matches!(&op, NodeOp::Push { .. } | NodeOp::Pull { .. }) { outputs[0].kind = OutputKind::Image; }
        let bindings = if matches!(&op, NodeOp::AnimCurve { .. } | NodeOp::Pattern { .. } | NodeOp::VectorField { .. }) { std::collections::BTreeMap::from([("time".into(), "$time".into())]) } else { Default::default() };
        self.nodes.push(Node { id, name, description: String::new(), color: None, disabled: false, inputs: vec![None; op.input_count()], input_outputs: vec![0; op.input_count()], outputs, reference: None, animation: Default::default(), bindings, op });
        Ok(id)
    }

    pub fn set_op(&mut self, id: NodeId, op: NodeOp) -> Result<(), Error> {
        op.validate()?;
        let node = self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        if op.input_count() != node.inputs.len() {
            if matches!((&node.op, &op), (NodeOp::SdfMeta { .. }, NodeOp::SdfMeta { .. }) | (NodeOp::DataMerge { .. }, NodeOp::DataMerge { .. })) {
                node.inputs.resize(op.input_count(), None);
                node.input_outputs.resize(op.input_count(), 0);
                if matches!(&op, NodeOp::SdfMeta { .. }) { node.animation.remove("weights"); }
            } else { return Err(Error::Invalid("new operation has a different input count".into())); }
        }
        if matches!(node.op, NodeOp::ExternalSource { .. }) && !matches!(op, NodeOp::ExternalSource { .. }) {
            node.outputs = default_output_ports();
        }
        if matches!(&op, NodeOp::Viewer | NodeOp::AnimCurve { .. }) {
            node.outputs.clear();
        } else if node.outputs.is_empty() {
            node.outputs = default_output_ports();
        }
        if let NodeOp::Container { outputs, content, .. } = &op {
            node.outputs = Self::container_output_ports(content, *outputs);
        }
        if !node.outputs.is_empty() && matches!(&op, NodeOp::Read { .. } | NodeOp::ImageInput | NodeOp::Write { .. } | NodeOp::Background { .. } | NodeOp::Checkerboard { .. } | NodeOp::Pattern { .. } | NodeOp::VectorField { .. } | NodeOp::Displace { .. } | NodeOp::Shape { .. } | NodeOp::Ramp { .. } | NodeOp::PolyCurve { .. } | NodeOp::Fit { .. } | NodeOp::Blur { .. } | NodeOp::Pan { .. } | NodeOp::Transform { .. } | NodeOp::Crop { .. } | NodeOp::Grade { .. } | NodeOp::ColorCorrect { .. } | NodeOp::Merge { .. } | NodeOp::ChannelMath { .. } | NodeOp::RasterMix { .. } | NodeOp::ChannelShuffle { .. } | NodeOp::AlphaMult { .. } | NodeOp::Flip { .. } | NodeOp::FourPoints { .. } | NodeOp::Symmetry { .. } | NodeOp::Line { .. } | NodeOp::Push { .. } | NodeOp::Pull { .. }) {
            node.outputs[0].name = "raster".into();
        }
        ensure_drawing_output(&op, &mut node.outputs);
        if matches!(&op, NodeOp::Push { .. } | NodeOp::Pull { .. }) { node.outputs[0].kind = OutputKind::Image; }
        if matches!(&op, NodeOp::AnimCurve { .. } | NodeOp::Pattern { .. } | NodeOp::VectorField { .. }) && !matches!(&node.op, NodeOp::AnimCurve { .. } | NodeOp::Pattern { .. } | NodeOp::VectorField { .. }) { node.bindings.insert("time".into(), "$time".into()); }
        node.op = op;
        Ok(())
    }

    pub fn replace_parameter_state(&mut self, node: Node) -> Result<(), Error> {
        node.op.validate()?;
        let id = node.id;
        let original = self.nodes.iter_mut().find(|item| item.id == id).ok_or(Error::MissingNode(id))?;
        if original.op.input_count() != node.op.input_count() { return Err(Error::Invalid("parameter update changed input count".into())); }
        original.op = node.op;
        original.animation = node.animation;
        original.bindings = node.bindings;
        Ok(())
    }

    pub fn rename(&mut self, id: NodeId, name: impl Into<String>) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        let name = name.into();
        if name.starts_with('$') { return Err(Error::Invalid("node names cannot start with $".into())); }
        node.name = name;
        Ok(())
    }

    pub fn set_style(&mut self, id: NodeId, description: String, color: Option<[u8; 3]>) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        node.description = description;
        node.color = color;
        Ok(())
    }

    pub fn set_disabled(&mut self, id: NodeId, disabled: bool) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        node.disabled = disabled;
        Ok(())
    }

    pub fn insert_into_connection(&mut self, inserted: NodeId, target: NodeId, input: usize) -> Result<(), Error> {
        if inserted == target {
            return Err(Error::Cycle);
        }
        let node = self.node(inserted).ok_or(Error::MissingNode(inserted))?;
        if node.inputs.is_empty() {
            return Err(Error::Invalid("pipeline insertion requires a node with an input".into()));
        }
        let downstream = self.node(target).ok_or(Error::MissingNode(target))?;
        let source = downstream.inputs.get(input).ok_or(Error::MissingInput(target, input))?.ok_or(Error::MissingInput(target, input))?;
        let source_output = downstream.input_outputs.get(input).copied().unwrap_or(0);
        if source == inserted {
            return Err(Error::Cycle);
        }
        let mut updated = self.clone();
        updated.connect_output(source, source_output, inserted, 0)?;
        updated.connect(inserted, target, input)?;
        updated.validate()?;
        *self = updated;
        Ok(())
    }

    pub fn insert_after(&mut self, source: NodeId, inserted: NodeId) -> Result<(), Error> {
        let node = self.node(inserted).ok_or(Error::MissingNode(inserted))?;
        if node.inputs.is_empty() || node.inputs.iter().any(Option::is_some) {
            return Err(Error::Invalid("insert-after requires a node with disconnected inputs".into()));
        }
        self.node(source).ok_or(Error::MissingNode(source))?;
        let mut updated = self.clone();
        for consumer in &mut updated.nodes {
            if consumer.id == inserted {
                continue;
            }
            let input_count = consumer.inputs.len();
            for (index, upstream) in consumer.inputs.iter_mut().enumerate() {
                if *upstream == Some(source) && consumer.input_outputs.get(index).copied().unwrap_or(0) == 0 {
                    *upstream = Some(inserted);
                    consumer.input_outputs.resize(input_count, 0);
                    consumer.input_outputs[index] = 0;
                }
            }
        }
        updated.connect(source, inserted, 0)?;
        updated.validate()?;
        *self = updated;
        Ok(())
    }

    pub fn replace(&mut self, id: NodeId, op: NodeOp) -> Result<(), Error> {
        op.validate()?;
        let current = self.node(id).ok_or(Error::MissingNode(id))?.clone();
        let new_count = op.input_count();
        let mut replacement = current;
        replacement.inputs.resize(new_count, None);
        replacement.input_outputs.resize(new_count, 0);
        if matches!(&replacement.op, NodeOp::PolyCurve { .. } | NodeOp::SdfMeta { .. }) && !matches!(&op, NodeOp::PolyCurve { .. } | NodeOp::SdfMeta { .. } | NodeOp::Container { .. }) { replacement.outputs.truncate(1); }
        if matches!(&replacement.op, NodeOp::ExternalSource { .. }) && !matches!(&op, NodeOp::ExternalSource { .. }) { replacement.outputs = default_output_ports(); }
        if matches!(&op, NodeOp::Viewer | NodeOp::AnimCurve { .. }) {
            replacement.outputs.clear();
        } else if replacement.outputs.is_empty() {
            replacement.outputs = default_output_ports();
        }
        if !replacement.outputs.is_empty() && matches!(&op, NodeOp::Pattern { .. } | NodeOp::VectorField { .. } | NodeOp::Displace { .. } | NodeOp::Grade { .. } | NodeOp::ColorCorrect { .. } | NodeOp::Merge { .. } | NodeOp::ChannelMath { .. } | NodeOp::RasterMix { .. } | NodeOp::Shape { .. } | NodeOp::Ramp { .. } | NodeOp::PolyCurve { .. }) {
            replacement.outputs[0].name = "raster".into();
        }
        if let NodeOp::Container { outputs, content, .. } = &op {
            replacement.outputs = Self::container_output_ports(content, *outputs);
        }
        ensure_drawing_output(&op, &mut replacement.outputs);
        if matches!(&op, NodeOp::AnimCurve { .. } | NodeOp::Pattern { .. } | NodeOp::VectorField { .. }) && !matches!(&replacement.op, NodeOp::AnimCurve { .. } | NodeOp::Pattern { .. } | NodeOp::VectorField { .. }) { replacement.bindings.insert("time".into(), "$time".into()); }
        replacement.op = op;
        let index = self.nodes.iter().position(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        let previous = std::mem::replace(&mut self.nodes[index], replacement);
        if let Err(error) = self.validate() {
            self.nodes[index] = previous;
            return Err(error);
        }
        Ok(())
    }

    pub fn assign_reference(&mut self, id: NodeId, origin: ReferenceOrigin) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        node.reference = Some(origin);
        Ok(())
    }

    pub fn set_outputs(&mut self, id: NodeId, mut outputs: Vec<OutputPort>) -> Result<(), Error> {
        let viewer = matches!(self.node(id).ok_or(Error::MissingNode(id))?.op, NodeOp::Viewer | NodeOp::AnimCurve { .. });
        if viewer && !outputs.is_empty() {
            return Err(Error::Invalid("Parameter-only node or Viewer has no output ports".into()));
        }
        if !viewer && (outputs.is_empty() || outputs.len() > 64) {
            return Err(Error::Invalid("node requires 1..64 packet outputs".into()));
        }
        ensure_drawing_output(&self.node(id).ok_or(Error::MissingNode(id))?.op, &mut outputs);
        if outputs.len() > 64 { return Err(Error::Invalid("too many output ports".into())); }
        if outputs.len() < self.node(id).ok_or(Error::MissingNode(id))?.outputs.len() && self.nodes.iter().any(|other| other.inputs.iter().enumerate().any(|(index, from)| *from == Some(id) && other.input_outputs.get(index).copied().unwrap_or(0) >= outputs.len())) {
            return Err(Error::Invalid("output is still connected".into()));
        }
        self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?.outputs = outputs;
        Ok(())
    }

    pub fn mark_missing_reference(&mut self, id: NodeId) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        node.op = NodeOp::Placeholder { inputs: node.inputs.len(), outputs: node.outputs.len() };
        Ok(())
    }

    pub fn restore_missing_reference(&mut self, id: NodeId, op: NodeOp) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        if !matches!(node.op, NodeOp::Placeholder { .. }) { return Ok(()); }
        let inputs = op.input_count();
        node.inputs.resize(inputs, None);
        node.input_outputs.resize(inputs, 0);
        ensure_drawing_output(&op, &mut node.outputs);
        node.op = op;
        Ok(())
    }

    fn bypass_consumers(&mut self, id: NodeId, source: Option<NodeId>, output: usize) {
        for consumer in &mut self.nodes {
            if consumer.id == id {
                continue;
            }
            let input_count = consumer.inputs.len();
            consumer.input_outputs.resize(input_count, 0);
            for (index, upstream) in consumer.inputs.iter_mut().enumerate() {
                if *upstream == Some(id) {
                    *upstream = source;
                    consumer.input_outputs[index] = if source.is_some() { output } else { 0 };
                }
            }
        }
    }

    pub fn detach(&mut self, id: NodeId, mode: DetachMode) -> Result<(), Error> {
        let node = self.node(id).ok_or(Error::MissingNode(id))?;
        let first_source = node.inputs.first().copied().flatten();
        let first_output = node.input_outputs.first().copied().unwrap_or(0);
        let mut updated = self.clone();
        if mode != DetachMode::Inputs {
            updated.bypass_consumers(id, first_source, first_output);
        }
        if mode != DetachMode::Outputs {
            let node = updated.nodes.iter_mut().find(|candidate| candidate.id == id).ok_or(Error::MissingNode(id))?;
            node.inputs.fill(None);
            node.input_outputs.fill(0);
        }
        updated.validate()?;
        *self = updated;
        Ok(())
    }

    pub fn remove(&mut self, id: NodeId) -> Result<(), Error> {
        let node = self.node(id).ok_or(Error::MissingNode(id))?;
        if matches!(node.op, NodeOp::ContainerOutput { .. }) && self.nodes.iter().filter(|other| matches!(other.op, NodeOp::ContainerOutput { .. })).count() == 1 {
            return Err(Error::Invalid("the last Container Output cannot be removed".into()));
        }
        if node.reference.is_some() {
            return Err(Error::Invalid("referenced nodes cannot be removed".into()));
        }
        let first_source = node.inputs.first().copied().flatten();
        let first_output = node.input_outputs.first().copied().unwrap_or(0);
        let mut updated = self.clone();
        updated.bypass_consumers(id, first_source, first_output);
        updated.nodes.retain(|candidate| candidate.id != id);
        updated.validate()?;
        *self = updated;
        Ok(())
    }

    pub fn connect(&mut self, source: NodeId, target: NodeId, input: usize) -> Result<(), Error> {
        self.connect_output(source, 0, target, input)
    }

    pub fn connect_output(&mut self, source: NodeId, source_output: usize, target: NodeId, input: usize) -> Result<(), Error> {
        let source_node = self.node(source).ok_or(Error::MissingNode(source))?;
        if matches!(source_node.op, NodeOp::Viewer) || source_output >= source_node.outputs.len() {
            return Err(Error::Invalid(format!("node {source} has no output {source_output}")));
        }
        let target_node = self.node(target).ok_or(Error::MissingNode(target))?;
        if input >= target_node.inputs.len() {
            return Err(Error::Invalid(format!("node {target} has no input {input}")));
        }
        if self.depends_on(source, target, &mut HashSet::new()) {
            return Err(Error::Cycle);
        }
        if let Some(node) = self.nodes.iter_mut().find(|node| node.id == target) {
            node.inputs[input] = Some(source);
            node.input_outputs.resize(node.inputs.len(), 0);
            node.input_outputs[input] = source_output;
        }
        Ok(())
    }

    pub fn disconnect(&mut self, target: NodeId, input: usize) -> Result<(), Error> {
        let node = self.nodes.iter_mut().find(|node| node.id == target).ok_or(Error::MissingNode(target))?;
        let slot = node.inputs.get_mut(input).ok_or_else(|| Error::Invalid(format!("node {target} has no input {input}")))?;
        *slot = None;
        if let Some(output) = node.input_outputs.get_mut(input) { *output = 0; }
        Ok(())
    }

    fn depends_on(&self, start: NodeId, needle: NodeId, seen: &mut HashSet<NodeId>) -> bool {
        if start == needle {
            return true;
        }
        if !seen.insert(start) {
            return false;
        }
        self.node(start).is_some_and(|node| {
            node.inputs.iter().flatten().any(|input| self.depends_on(*input, needle, seen))
        })
    }

    pub fn from_container_content(content: &serde_json::Value) -> Result<Graph, Error> {
        let inner = content.get("graph").ok_or_else(|| Error::Invalid("Container content requires a graph field".into()))?;
        serde_json::from_value::<Graph>(inner.clone()).map_err(|error| Error::Invalid(format!("invalid container graph: {error}")))
    }

    fn boundary_indices(graph: &Graph, is_input: bool) -> Vec<usize> {
        let mut indices: Vec<_> = graph.nodes().iter().filter_map(|node| match &node.op {
            NodeOp::ContainerInput { index } if is_input => Some(*index),
            NodeOp::ContainerOutput { index } if !is_input => Some(*index),
            _ => None,
        }).collect();
        indices.sort_unstable();
        indices
    }

    fn container_output_ports(content: &serde_json::Value, count: usize) -> Vec<OutputPort> {
        let inner = Self::from_container_content(content).ok();
        (0..count).map(|index| OutputPort {
            name: inner.as_ref().and_then(|graph| graph.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerOutput { index: slot } if slot == index))).map(|node| node.name.clone()).unwrap_or_else(|| format!("Output {}", index + 1)),
            kind: OutputKind::RgbaImage,
        }).collect()
    }

    pub fn scoped(&self, path: &[NodeId]) -> Result<Graph, Error> {
        let mut graph = self.clone();
        for id in path {
            let node = graph.node(*id).ok_or(Error::MissingNode(*id))?;
            let NodeOp::Container { content, .. } = &node.op else { return Err(Error::Invalid(format!("node {id} is not a container"))); };
            graph = Self::from_container_content(content)?;
        }
        Ok(graph)
    }

    pub fn update_container(&mut self, path: &[NodeId], mut inner: Graph) -> Result<(), Error> {
        if path.is_empty() { return Err(Error::Invalid("container path cannot be empty".into())); }
        let mut next = self.clone();
        next.update_container_inner(path, &mut inner)?;
        next.validate()?;
        *self = next;
        Ok(())
    }

    fn update_container_inner(&mut self, path: &[NodeId], inner: &mut Graph) -> Result<(), Error> {
        let id = path[0];
        let position = self.nodes.iter().position(|node| node.id == id).ok_or(Error::MissingNode(id))?;
        let NodeOp::Container { content, .. } = &self.nodes[position].op else { return Err(Error::Invalid(format!("node {id} is not a container"))); };
        if path.len() > 1 {
            let mut child = Self::from_container_content(content)?;
            child.update_container_inner(&path[1..], inner)?;
            *inner = child;
        }
        let previous = Self::from_container_content(content)?;
        let mut old_input_map = std::collections::HashMap::new();
        let mut old_output_map = std::collections::HashMap::new();
        for node in previous.nodes() {
            match node.op {
                NodeOp::ContainerInput { index } => { old_input_map.insert(node.id, index); }
                NodeOp::ContainerOutput { index } => { old_output_map.insert(node.id, index); }
                _ => {}
            }
        }
        let mut input_nodes: Vec<_> = inner.nodes.iter().filter_map(|node| match node.op { NodeOp::ContainerInput { index } => Some((node.id, index)), _ => None }).collect();
        let mut output_nodes: Vec<_> = inner.nodes.iter().filter_map(|node| match node.op { NodeOp::ContainerOutput { index } => Some((node.id, index)), _ => None }).collect();
        input_nodes.sort_by_key(|(id, index)| (*index, *id));
        output_nodes.sort_by_key(|(id, index)| (*index, *id));
        if input_nodes.len() > 64 || output_nodes.is_empty() || output_nodes.len() > 64 { return Err(Error::Invalid("container requires 0..64 inputs and 1..64 outputs".into())); }
        let input_reindex: std::collections::HashMap<usize,usize> = input_nodes.iter().enumerate().filter_map(|(new, (node, _))| old_input_map.get(node).map(|old| (*old, new))).collect();
        let output_reindex: std::collections::HashMap<usize,usize> = output_nodes.iter().enumerate().filter_map(|(new, (node, _))| old_output_map.get(node).map(|old| (*old, new))).collect();
        for (new, (node, _)) in input_nodes.iter().enumerate() { if let Some(slot) = inner.nodes.iter_mut().find(|candidate| candidate.id == *node) { slot.op = NodeOp::ContainerInput { index: new }; } }
        for (new, (node, _)) in output_nodes.iter().enumerate() { if let Some(slot) = inner.nodes.iter_mut().find(|candidate| candidate.id == *node) { slot.op = NodeOp::ContainerOutput { index: new }; } }
        for consumer in &mut self.nodes {
            for (slot, source) in consumer.inputs.iter_mut().enumerate() {
                if *source == Some(id) {
                    let old = consumer.input_outputs.get(slot).copied().unwrap_or(0);
                    if let Some(new) = output_reindex.get(&old) { consumer.input_outputs[slot] = *new; }
                    else { *source = None; consumer.input_outputs[slot] = 0; }
                }
            }
        }
        let instance = &mut self.nodes[position];
        let old_inputs = instance.inputs.clone();
        let old_input_outputs = instance.input_outputs.clone();
        instance.inputs = vec![None; input_nodes.len()];
        instance.input_outputs = vec![0; input_nodes.len()];
        for (old, new) in input_reindex {
            instance.inputs[new] = old_inputs.get(old).copied().flatten();
            instance.input_outputs[new] = old_input_outputs.get(old).copied().unwrap_or(0);
        }
        let NodeOp::Container { inputs, outputs, content } = &mut instance.op else { unreachable!() };
        *inputs = input_nodes.len();
        *outputs = output_nodes.len();
        *content = serde_json::json!({ "graph": inner });
        instance.outputs = Self::container_output_ports(content, *outputs);
        Ok(())
    }

    pub fn validate(&self) -> Result<(), Error> { self.validate_depth(0) }

    fn validate_depth(&self, depth: usize) -> Result<(), Error> {
        if depth > 16 { return Err(Error::Invalid("container nesting exceeds 16 levels".into())); }
        if self.version != 1 {
            return Err(Error::Invalid(format!("unsupported graph version {}", self.version)));
        }
        if self.nodes.len() > MAX_NODES {
            return Err(Error::Invalid("too many nodes".into()));
        }
        ContextNode::new(0, 0.0, self.context_fields.clone()).map_err(Error::Invalid)?;
        let mut ids = HashSet::new();
        for node in &self.nodes {
            if node.name.starts_with('$') { return Err(Error::Invalid("node names cannot start with $".into())); }
            if node.id == 0 || !ids.insert(node.id) {
                return Err(Error::Invalid("zero or duplicate node ID".into()));
            }
            node.op.validate()?;
            if matches!(node.op, NodeOp::CurveSelect { .. }) && node.outputs != vec![OutputPort { name: "Curves".into(), kind: OutputKind::Curve }] { return Err(Error::Invalid("CurveSelect must have one typed curves output".into())); }
            if matches!(node.op, NodeOp::ExternalSource { .. }) && node.outputs != vec![OutputPort { name: "Raster + Curves".into(), kind: OutputKind::Image }, OutputPort { name: "Raster".into(), kind: OutputKind::RgbaImage }, OutputPort { name: "Curves".into(), kind: OutputKind::Curve }] { return Err(Error::Invalid("ExternalSource must have exactly three standard outputs".into())); }
            if matches!(node.op, NodeOp::AnimCurve { .. }) && !node.outputs.is_empty() { return Err(Error::Invalid("AnimCurve has no raster ports".into())); }
            if let NodeOp::Container { inputs, outputs, content } = &node.op {
                let nested = Self::from_container_content(content)?;
                let input_ids = Self::boundary_indices(&nested, true);
                let output_ids = Self::boundary_indices(&nested, false);
                if input_ids != (0..*inputs).collect::<Vec<_>>() || output_ids != (0..*outputs).collect::<Vec<_>>() {
                    return Err(Error::Invalid(format!("Container {} ports do not match its internal Input/Output nodes", node.id)));
                }
                nested.validate_depth(depth + 1)?;
                if node.outputs.len() != *outputs { return Err(Error::Invalid(format!("Container {} output port count mismatch", node.id))); }
            }
            // Legacy serialized Viewer nodes may still include their old RGBA port;
            // it is ignored and never becomes connectable. New Viewers have zero ports.
            let legacy_viewer = matches!(node.op, NodeOp::Viewer) && node.outputs.len() == 1 && node.outputs[0].kind == OutputKind::RgbaImage;
            let terminal_viewer = matches!(node.op, NodeOp::Viewer | NodeOp::AnimCurve { .. }) && node.outputs.is_empty();
            if !(legacy_viewer || terminal_viewer) && (node.outputs.is_empty() || node.outputs.len() > 64) {
                return Err(Error::Invalid(format!("invalid outputs on node {}", node.id)));
            }
            if !matches!(node.op, NodeOp::Viewer | NodeOp::AnimCurve { .. }) && node.outputs.is_empty() {
                return Err(Error::Invalid(format!("node {} requires an output port", node.id)));
            }
            if !node.input_outputs.is_empty() && node.input_outputs.len() != node.inputs.len() {
                return Err(Error::Invalid(format!("invalid source output mapping on node {}", node.id)));
            }
            if node.inputs.len() != node.op.input_count() {
                return Err(Error::Invalid(format!("wrong input count on node {}", node.id)));
            }
        }
        if ids.iter().any(|id| *id >= self.next_id) {
            return Err(Error::Invalid("next node ID must exceed existing IDs".into()));
        }
        for node in &self.nodes {
            for (index, from) in node.inputs.iter().enumerate() {
                if let Some(source_id) = from {
                    let from_node = self.node(*source_id).ok_or(Error::MissingNode(*source_id))?;
                    if matches!(from_node.op, NodeOp::Viewer) || node.input_outputs.get(index).copied().unwrap_or(0) >= from_node.outputs.len() {
                        return Err(Error::Invalid(format!("invalid output index for node {source_id}")));
                    }
                }
            }
        }
        let mut visited = HashSet::new();
        let mut visiting = HashSet::new();
        for node in &self.nodes {
            self.validate_dfs(node.id, &mut visiting, &mut visited)?;
        }
        Ok(())
    }

    fn validate_dfs(&self, id: NodeId, visiting: &mut HashSet<NodeId>, visited: &mut HashSet<NodeId>) -> Result<(), Error> {
        if visited.contains(&id) {
            return Ok(());
        }
        if !visiting.insert(id) {
            return Err(Error::Cycle);
        }
        let node = self.node(id).ok_or(Error::MissingNode(id))?;
        for source in node.inputs.iter().flatten() {
            self.validate_dfs(*source, visiting, visited)?;
        }
        visiting.remove(&id);
        visited.insert(id);
        Ok(())
    }

    pub fn demo() -> Result<(Self, NodeId), Error> {
        let mut graph = Self::new();
        let background = graph.add(NodeOp::Solid { rgba: [0.1, 0.2, 0.6, 1.0] }, "Background")?;
        let foreground = graph.add(NodeOp::Solid { rgba: [1.0, 0.4, 0.1, 0.5] }, "Foreground")?;
        let exposure = graph.add(NodeOp::Exposure { stops: 0.5 }, "Exposure")?;
        let over = graph.add(NodeOp::Over, "Over")?;
        let output = graph.add(NodeOp::Output, "Output")?;
        graph.connect(foreground, exposure, 0)?;
        graph.connect(exposure, over, 0)?;
        graph.connect(background, over, 1)?;
        graph.connect(over, output, 0)?;
        Ok((graph, output))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pixel {
    pub rgba: [f32; 4],
}

impl Pixel {
    pub fn from_straight(rgba: [f32; 4]) -> Self {
        Self { rgba: [rgba[0] * rgba[3], rgba[1] * rgba[3], rgba[2] * rgba[3], rgba[3]] }
    }

    pub fn straight(&self) -> [f32; 4] {
        let a = self.rgba[3];
        if a == 0.0 {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [self.rgba[0] / a, self.rgba[1] / a, self.rgba[2] / a, a]
        }
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<Pixel>,
}

impl Frame {
    pub fn pixel(&self, x: u32, y: u32) -> Option<Pixel> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        self.pixels.get(idx).copied()
    }
}

#[derive(Debug)]
pub enum Error {
    Invalid(String),
    MissingNode(NodeId),
    MissingInput(NodeId, usize),
    Cycle,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(msg) => write!(f, "{msg}"),
            Self::MissingNode(id) => write!(f, "node {id} does not exist"),
            Self::MissingInput(id, slot) => write!(f, "node {id} input {slot} is not connected"),
            Self::Cycle => write!(f, "graph contains a cycle"),
        }
    }
}
impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_modify_graph_roundtrip() {
        let mut graph = Graph::new();
        let particles = graph.add(NodeOp::particle_emit_default(), "Particles").unwrap();
        let raster = graph.add(NodeOp::Solid { rgba: [0.5; 4] }, "Raster").unwrap();
        let modifier = graph.add(NodeOp::particle_modify_default(), "Modify").unwrap();
        graph.connect(particles, modifier, 0).unwrap();
        graph.connect(raster, modifier, 1).unwrap();
        graph.validate().unwrap();
        let loaded: Graph = serde_json::from_str(&serde_json::to_string(&graph).unwrap()).unwrap();
        let node = loaded.node(modifier).unwrap();
        assert_eq!(node.op, NodeOp::particle_modify_default());
        assert_eq!(node.inputs, vec![Some(particles), Some(raster)]);
        assert_eq!(node.outputs[0].kind, OutputKind::Geometry);
    }

    #[test]
    fn particle_graph_roundtrip_and_ports() {
        let mut graph = Graph::new();
        let emit = graph.add(NodeOp::particle_emit_default(), "Emit").unwrap();
        let simulate = graph.add(NodeOp::particle_simulate_default(), "Simulate").unwrap();
        let render = graph.add(NodeOp::particle_render_default(), "Render").unwrap();
        assert_eq!(graph.node(emit).unwrap().inputs.len(), 2);
        assert_eq!(graph.node(emit).unwrap().outputs[0].kind, OutputKind::Geometry);
        graph.connect(emit, simulate, 0).unwrap();
        graph.connect(simulate, render, 0).unwrap();
        graph.validate().unwrap();
        let loaded: Graph = serde_json::from_str(&serde_json::to_string(&graph).unwrap()).unwrap();
        assert_eq!(loaded.node(simulate).unwrap().inputs[0], Some(emit));
    }

    #[test]
    fn grade_and_color_correct_get_source_and_optional_mask_sockets() {
        let mut graph = Graph::new();
        for operation in [NodeOp::grade_default(), NodeOp::color_correct_default()] {
            assert_eq!(operation.input_count(), 2);
            assert_eq!(operation.input_name(0), "Source");
            assert_eq!(operation.input_name(1), "Mask");
            let id = graph.add(operation, "Correction").unwrap();
            assert_eq!(graph.node(id).unwrap().inputs, vec![None, None]);
        }
        graph.validate().unwrap();
        let mut legacy = serde_json::to_value(&graph).unwrap();
        for node in legacy["nodes"].as_array_mut().unwrap() {
            node["inputs"] = serde_json::json!([null]);
            node["input_outputs"] = serde_json::json!([0]);
            node["op"].as_object_mut().unwrap().remove("mask_channel");
            node["op"].as_object_mut().unwrap().remove("mask_invert");
        }
        let restored: Graph = serde_json::from_value(legacy).unwrap();
        restored.validate().unwrap();
        for node in restored.nodes() {
            assert_eq!(node.inputs, vec![None, None]);
            assert_eq!(node.input_outputs, vec![0, 0]);
            assert_eq!(node.op.input_name(1), "Mask");
        }
    }

    #[test]
    fn named_point_selectors_keep_old_graphs_and_onscreen_handles() {
        let old: NodeOp = serde_json::from_str(r#"{"kind":"four_points","corners":[[0,0],[1,0],[1,1],[0,1]]}"#).unwrap();
        assert_eq!(old, NodeOp::four_points_default());
        assert_eq!(old.onscreen_controls().len(), 4);
        assert_eq!(NodeOp::symmetry_default().onscreen_controls().len(), 2);
        assert_eq!(NodeOp::line_default().onscreen_controls().len(), 2);
        let mut op = NodeOp::four_points_default();
        if let NodeOp::FourPoints { corner_names, .. } = &mut op { corner_names[2] = "tracked.corner".into(); }
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(serde_json::from_str::<NodeOp>(&json).unwrap(), op);
        let mut graph = Graph::new();
        graph.add(op, "4Points").unwrap();
        let mut bad = NodeOp::line_default();
        if let NodeOp::Line { first_name, .. } = &mut bad { *first_name = "bad\nname".into(); }
        assert!(graph.add(bad, "Invalid").is_err());
    }

    #[test]
    fn line_cap_defaults_to_butt_for_legacy_json_and_roundtrips() {
        let original = NodeOp::line_default();
        let mut legacy = serde_json::to_value(&original).unwrap();
        let map = legacy.as_object_mut().expect("internally tagged Line operation");
        assert_eq!(map.remove("cap"), Some(serde_json::json!("butt")));
        let restored: NodeOp = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored, original);
        let mut round = restored;
        if let NodeOp::Line { cap, .. } = &mut round { *cap = StrokeCap::Round; }
        let json = serde_json::to_string(&round).unwrap();
        assert_eq!(serde_json::from_str::<NodeOp>(&json).unwrap(), round);
    }

    #[test]
    fn raster_transform_nodes_roundtrip_and_have_one_input() {
        let variants = [
            NodeOp::channel_shuffle_default(), NodeOp::alpha_mult_default(), NodeOp::flip_default(),
            NodeOp::four_points_default(), NodeOp::symmetry_default(), NodeOp::line_default(),
        ];
        for op in variants {
            assert_eq!(op.input_count(), 1);
            let json = serde_json::to_string(&op).unwrap();
            let parsed: NodeOp = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, op);
            let mut graph = Graph::new();
            let id = graph.add(op, "Raster FX").unwrap();
            assert_eq!(graph.node(id).unwrap().outputs.len(), 1);
        }
        let mut graph = Graph::new();
        assert!(graph.add(NodeOp::ChannelShuffle { shuffle: "RZBA".into() }, "Invalid").is_err());
        let mut bad_symmetry = NodeOp::symmetry_default();
        if let NodeOp::Symmetry { sides, .. } = &mut bad_symmetry { *sides = 1; }
        assert!(graph.add(bad_symmetry, "Invalid").is_err());
    }

    #[test]
    fn raster_mix_node_is_serializable_and_uses_three_raster_inputs() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::raster_mix_default(), "RasterMix").unwrap();
        let node = graph.node(id).unwrap();
        assert_eq!(node.inputs.len(), 3);
        assert_eq!((0..3).map(|slot| node.op.input_name(slot)).collect::<Vec<_>>(), vec!["A", "B", "Mask"]);
        let saved = serde_json::to_string(&graph).unwrap();
        let restored: Graph = serde_json::from_str(&saved).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.node(id).unwrap().op, NodeOp::raster_mix_default());
        assert_eq!(restored.node(id).unwrap().outputs[0].name, "raster");
        assert!(graph.set_op(id, NodeOp::RasterMix { mix: 1.5, mask_channel: MaskChannel::Luma, mask_invert: false }).is_err());
    }

    #[test]
    fn external_source_round_trips_with_three_typed_outputs() {
        use super::*;
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::ExternalSource { excluded: Vec::new() }, "From AniCraft").unwrap();
        let node = graph.node(id).unwrap();
        assert_eq!(node.inputs.len(), 0);
        assert_eq!(node.outputs.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Raster + Curves", "Raster", "Curves"]);
        assert_eq!(node.outputs[2].kind, OutputKind::Curve);
        let saved = serde_json::to_string(&graph).unwrap();
        let loaded: Graph = serde_json::from_str(&saved).unwrap();
        loaded.validate().unwrap();
        assert!(matches!(loaded.node(id).unwrap().op, NodeOp::ExternalSource { .. }));
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect_output(id, 1, viewer, 0).unwrap();
        assert_eq!(graph.node(viewer).unwrap().input_outputs[0], 1);
    }

    #[test]
    fn legacy_single_socket_polycurve_is_migrated_without_reconnecting_source() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Shape { mode: ShapeMode::Box, rgba: [1.0; 4], corner_one: [0.0; 2], corner_two: [100.0; 2], options: GeneratorOptions::default() }, "Source").unwrap();
        let curve = graph.add(NodeOp::poly_curve_default(), "Curve").unwrap();
        graph.connect(source, curve, 0).unwrap();
        let mut wire = serde_json::to_value(&graph).unwrap();
        let node = wire["nodes"].as_array_mut().unwrap().iter_mut().find(|node| node["id"] == serde_json::json!(curve)).unwrap();
        node["inputs"] = serde_json::json!([source]);
        node["input_outputs"] = serde_json::json!([0]);
        let loaded: Graph = serde_json::from_value(wire).unwrap();
        assert_eq!(loaded.node(curve).unwrap().inputs, vec![Some(source), None]);
        assert_eq!(loaded.node(curve).unwrap().input_outputs, vec![0, 0]);
    }

    #[test]
    fn polycurve_raster_socket_and_legacy_graph_upgrade() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [1.0; 4], width: 64, height: 64 }, "Image").unwrap();
        let curve = graph.add(NodeOp::poly_curve_default(), "Curve").unwrap();
        assert_eq!(graph.node(curve).unwrap().op.input_name(0), "Source");
        assert_eq!(graph.node(curve).unwrap().op.input_name(1), "Raster");
        graph.connect(source, curve, 1).unwrap();
        assert_eq!(graph.node(curve).unwrap().inputs, vec![None, Some(source)]);
        graph.disconnect(curve, 1).unwrap();
        graph.connect(source, curve, 0).unwrap();
        let mut legacy = serde_json::to_value(&graph).unwrap();
        let node = legacy["nodes"].as_array_mut().unwrap().iter_mut().find(|node| node["id"] == curve).unwrap();
        node["inputs"].as_array_mut().unwrap().truncate(1);
        node["input_outputs"].as_array_mut().unwrap().truncate(1);
        let migrated: Graph = serde_json::from_value(legacy).unwrap();
        migrated.validate().unwrap();
        assert_eq!(migrated.node(curve).unwrap().inputs, vec![Some(source), None]);
        assert_eq!(migrated.node(curve).unwrap().input_outputs, vec![0, 0]);
    }

    #[test]
    fn refuses_cycles_without_changing_connections() {
        let mut graph = Graph::new();
        let a = graph.add(NodeOp::Invert, "A").expect("A");
        let b = graph.add(NodeOp::Invert, "B").expect("B");
        graph.connect(a, b, 0).expect("A -> B");
        assert!(matches!(graph.connect(b, a, 0), Err(Error::Cycle)));
        assert_eq!(graph.node(a).expect("node A").inputs[0], None);
    }

    #[test]
    fn exported_graph_is_reusable() {
        let (graph, _) = Graph::demo().expect("demo");
        let json = serde_json::to_string(&graph).expect("serialize");
        let rebuilt: Graph = serde_json::from_str(&json).expect("deserialize");
        rebuilt.validate().expect("valid");
        assert_eq!(serde_json::to_value(&graph).unwrap(), serde_json::to_value(&rebuilt).unwrap());
    }


    #[test]
    fn pipeline_splice_is_atomic_and_keeps_downstream_connection() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [0.1, 0.2, 0.3, 1.0], width: 1920, height: 1080 }, "BG").unwrap();
        let output = graph.add(NodeOp::Output, "Out").unwrap();
        let exposure = graph.add(NodeOp::Exposure { stops: 1.0 }, "Exposure").unwrap();
        graph.connect(source, output, 0).unwrap();
        graph.insert_into_connection(exposure, output, 0).unwrap();
        assert_eq!(graph.node(exposure).unwrap().inputs[0], Some(source));
        assert_eq!(graph.node(output).unwrap().inputs[0], Some(exposure));
        graph.validate().unwrap();
        let other = graph.add(NodeOp::Solid { rgba: [0.0; 4] }, "Solid").unwrap();
        assert!(graph.node(other).unwrap().inputs.is_empty());
        let before = serde_json::to_value(&graph).unwrap();
        assert!(graph.insert_into_connection(other, output, 0).is_err());
        assert_eq!(serde_json::to_value(&graph).unwrap(), before);
        assert_eq!(graph.node(output).unwrap().inputs[0], Some(exposure));
    }

    #[test]
    fn pipeline_splice_accepts_background_with_raster_info_input() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Solid { rgba: [1.0; 4] }, "Source").unwrap();
        let output = graph.add(NodeOp::Output, "Out").unwrap();
        let background = graph.add(NodeOp::Background { rgba: [0.0; 4], width: 1920, height: 1080 }, "BG").unwrap();
        graph.connect(source, output, 0).unwrap();
        graph.insert_into_connection(background, output, 0).unwrap();
        assert_eq!(graph.node(background).unwrap().inputs, vec![Some(source)]);
        assert_eq!(graph.node(output).unwrap().inputs, vec![Some(background)]);
        graph.validate().unwrap();
    }

    #[test]
    fn node_style_roundtrip_accepts_legacy_documents() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        let mut value = serde_json::to_value(&graph).unwrap();
        for item in value["nodes"].as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove("description");
            item.as_object_mut().unwrap().remove("color");
        }
        let legacy: Graph = serde_json::from_value(value).unwrap();
        assert_eq!(legacy.node(id).unwrap().color, None);
        graph.set_style(id, "Preview A".into(), Some([40, 100, 160])).unwrap();
        let restored: Graph = serde_json::from_str(&serde_json::to_string(&graph).unwrap()).unwrap();
        assert_eq!(restored.node(id).unwrap().description, "Preview A");
        assert_eq!(restored.node(id).unwrap().color, Some([40, 100, 160]));
    }

    #[test]
    fn remove_disconnects_consumers() {
        let mut graph = Graph::new();
        let input = graph.add(NodeOp::Solid { rgba: [1.0, 0.0, 0.0, 1.0] }, "Color").expect("input");
        let output = graph.add(NodeOp::Output, "Out").expect("output");
        graph.connect(input, output, 0).expect("connect");
        graph.remove(input).expect("remove");
        assert_eq!(graph.node(output).expect("output").inputs[0], None);
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn standalone_graph_parameter_change() {
        let (mut graph, output) = Graph::demo().expect("graph");
        let exposed = graph.nodes().iter().find(|n| matches!(n.op, NodeOp::Exposure { .. })).unwrap().id;
        graph.set_op(exposed, NodeOp::Exposure { stops: 2.0 }).unwrap();
        graph.rename(exposed, "Brighter").unwrap();
        assert_eq!(graph.node(exposed).unwrap().name, "Brighter");
        graph.validate().unwrap();
        assert!(graph.node(output).is_some());
    }
}

#[cfg(test)]
mod reference_and_outputs_tests {
    use super::*;

    #[test]
    fn replace_preserves_consumer_and_matching_inputs() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [0.2, 0.3, 0.4, 1.0], width: 1920, height: 1080 }, "Background").unwrap();
        let grade = graph.add(NodeOp::Exposure { stops: 1.0 }, "Grade").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(background, grade, 0).unwrap();
        graph.connect(grade, viewer, 0).unwrap();
        graph.replace(grade, NodeOp::Merge { operation: MergeOperation::Over, mix: 1.0, format_source: MergeFormatSource::B, swap: false }).unwrap();
        assert_eq!(graph.node(grade).unwrap().inputs, vec![Some(background), None]);
        assert_eq!(graph.node(viewer).unwrap().inputs, vec![Some(grade)]);
        graph.validate().unwrap();
    }

    #[test]
    fn missing_reference_keeps_inputs_and_outputs_and_renders_black() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Exposure { stops: 0.5 }, "Blur:assets").unwrap();
        graph.set_outputs(id, vec![OutputPort { name: "RGBA".into(), kind: OutputKind::RgbaImage }, OutputPort { name: "Mask".into(), kind: OutputKind::Image }]).unwrap();
        graph.assign_reference(id, ReferenceOrigin { path: "missing.json".into(), namespace: "assets".into(), source_node_id: 32 }).unwrap();
        graph.mark_missing_reference(id).unwrap();
        assert!(graph.remove(id).is_err());
        let node = graph.node(id).unwrap();
        assert_eq!(node.inputs.len(), 1);
        assert_eq!(node.outputs.len(), 2);
        assert!(matches!(node.op, NodeOp::Placeholder { inputs: 1, outputs: 2 }));
        assert!(graph.node(id).is_some());
    }

    #[test]
    fn drawing_outputs_migrate_legacy_graphs_without_reindexing_raster() {
        let mut graph = Graph::new();
        let curve = graph.add(NodeOp::poly_curve_default(), "Curve").unwrap();
        let ramp = graph.add(NodeOp::ramp_default(), "Ramp").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "View").unwrap();
        graph.connect(curve, viewer, 0).unwrap();
        assert_eq!(graph.node(curve).unwrap().outputs.len(), 2);
        assert_eq!(graph.node(ramp).unwrap().outputs.len(), 1);
        let mut value = serde_json::to_value(&graph).unwrap();
        for node in value["nodes"].as_array_mut().unwrap() {
            if node["id"] == curve { node["outputs"].as_array_mut().unwrap().truncate(1); }
            if node["id"] == ramp { node["outputs"].as_array_mut().unwrap().push(serde_json::json!({"name":"ramp","kind":"ramp"})); }
        }
        let restored: Graph = serde_json::from_value(value).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.node(curve).unwrap().outputs.len(), 2);
        assert_eq!(restored.node(ramp).unwrap().outputs.len(), 1);
        assert_eq!(restored.node(viewer).unwrap().input_outputs[0], 0);
        let mut value = serde_json::to_value(&restored).unwrap();
        for node in value["nodes"].as_array_mut().unwrap() { if node["id"] == viewer { node["input_outputs"] = serde_json::json!([1]); } }
        let restored: Graph = serde_json::from_value(value).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.node(viewer).unwrap().input_outputs[0], 1);
    }

    #[test]
    fn legacy_particle_render_defaults_to_input_compositing_and_valid_fallback() {
        let mut legacy = serde_json::to_value(NodeOp::particle_render_default()).unwrap();
        for name in ["apply_to_input", "fallback_width", "fallback_height"] { legacy.as_object_mut().unwrap().remove(name); }
        let restored: NodeOp = serde_json::from_value(legacy).unwrap();
        assert!(matches!(restored, NodeOp::ParticleRender { apply_to_input: true, fallback_width: 1920, fallback_height: 1080, .. }));
    }

    #[test]
    fn source_output_index_survives_serialization() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [0.0; 4], width: 1920, height: 1080 }, "Source").unwrap();
        graph.set_outputs(source, vec![OutputPort { name: "RGBA".into(), kind: OutputKind::RgbaImage }, OutputPort { name: "Matte".into(), kind: OutputKind::Scalar }]).unwrap();
        let target = graph.add(NodeOp::Output, "Target").unwrap();
        graph.connect_output(source, 1, target, 0).unwrap();
        let restored: Graph = serde_json::from_str(&serde_json::to_string(&graph).unwrap()).unwrap();
        assert_eq!(restored.node(target).unwrap().input_outputs[0], 1);
        assert!(restored.node(target).is_some());
    }

    #[test]
    fn viewer_is_a_terminal_node_without_outputs() {
        let mut graph = Graph::new();
        let image = graph.add(NodeOp::Background { rgba: [0.1, 0.2, 0.3, 1.0], width: 1920, height: 1080 }, "Image").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        assert!(graph.node(viewer).unwrap().outputs.is_empty());
        graph.connect(image, viewer, 0).unwrap();
        assert!(graph.connect(viewer, image, 0).is_err());
        assert!(graph.set_outputs(viewer, default_output_ports()).is_err());
        graph.validate().unwrap();
    }

    #[test]
    fn legacy_graph_uses_primary_rgba_output() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        let mut value = serde_json::to_value(&graph).unwrap();
        let node = value["nodes"][0].as_object_mut().unwrap();
        node.remove("reference");
        node.remove("outputs");
        node.remove("input_outputs");
        let restored: Graph = serde_json::from_value(value).unwrap();
        assert_eq!(restored.node(id).unwrap().outputs[0].kind, OutputKind::RgbaImage);
        restored.validate().unwrap();
    }
}

#[cfg(test)]
mod topology_edit_tests {
    use super::*;

    fn chain() -> (Graph, NodeId, NodeId, NodeId, NodeId) {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [0.2, 0.3, 0.4, 1.0], width: 1920, height: 1080 }, "Source").unwrap();
        let effect = graph.add(NodeOp::Exposure { stops: 0.5 }, "Effect").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        let write = graph.add(NodeOp::Write { filename: "test.png".into(), first_frame: 1, last_frame: 1, frame_increment: 1, format: None, force_resolution: true, roi_rows: 16, delay: 0 , border: crate::FitBorderMode::Color, interpolation: crate::InterpolationMode::Bilinear , renderable: true }, "Write").unwrap();
        graph.connect(source, effect, 0).unwrap();
        graph.connect(effect, viewer, 0).unwrap();
        graph.connect(effect, write, 0).unwrap();
        (graph, source, effect, viewer, write)
    }

    #[test]
    fn deletion_bypasses_to_first_input_for_every_consumer() {
        let (mut graph, source, effect, viewer, write) = chain();
        graph.remove(effect).unwrap();
        assert!(graph.node(effect).is_none());
        assert_eq!(graph.node(viewer).unwrap().inputs, vec![Some(source)]);
        assert_eq!(graph.node(write).unwrap().inputs, vec![Some(source)]);
        graph.validate().unwrap();
    }

    #[test]
    fn deletion_preserves_the_first_inputs_source_output_index() {
        let (mut graph, source, effect, viewer, _) = chain();
        graph.set_outputs(source, vec![OutputPort { name: "RGBA".into(), kind: OutputKind::RgbaImage }, OutputPort { name: "Depth".into(), kind: OutputKind::Scalar }]).unwrap();
        graph.connect_output(source, 1, effect, 0).unwrap();
        graph.remove(effect).unwrap();
        assert_eq!(graph.node(viewer).unwrap().inputs[0], Some(source));
        assert_eq!(graph.node(viewer).unwrap().input_outputs[0], 1);
        graph.validate().unwrap();
    }

    #[test]
    fn deletion_without_source_disconnects_consumers() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [0.0; 4], width: 1920, height: 1080 }, "Source").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(source, viewer, 0).unwrap();
        graph.remove(source).unwrap();
        assert_eq!(graph.node(viewer).unwrap().inputs, vec![None]);
        assert_eq!(graph.node(viewer).unwrap().input_outputs[0], 0);
    }

    #[test]
    fn detaching_all_bypasses_downstream_and_clears_upstream() {
        let (mut graph, source, effect, viewer, _) = chain();
        graph.detach(effect, DetachMode::All).unwrap();
        assert_eq!(graph.node(viewer).unwrap().inputs, vec![Some(source)]);
        assert_eq!(graph.node(effect).unwrap().inputs, vec![None]);
        graph.validate().unwrap();
    }

    #[test]
    fn ctrl_detach_bypasses_outputs_but_keeps_inputs() {
        let (mut graph, source, effect, viewer, _) = chain();
        graph.detach(effect, DetachMode::Outputs).unwrap();
        assert_eq!(graph.node(viewer).unwrap().inputs, vec![Some(source)]);
        assert_eq!(graph.node(effect).unwrap().inputs, vec![Some(source)]);
        graph.validate().unwrap();
    }

    #[test]
    fn alt_detach_disconnects_inputs_but_preserves_outputs() {
        let (mut graph, _, effect, viewer, _) = chain();
        graph.detach(effect, DetachMode::Inputs).unwrap();
        assert_eq!(graph.node(viewer).unwrap().inputs, vec![Some(effect)]);
        assert_eq!(graph.node(effect).unwrap().inputs, vec![None]);
        graph.validate().unwrap();
    }

    #[test]
    fn insertion_after_redirects_all_primary_consumers() {
        let (mut graph, source, effect, viewer, write) = chain();
        let inserted = graph.add(NodeOp::Invert, "Inserted").unwrap();
        graph.insert_after(effect, inserted).unwrap();
        assert_eq!(graph.node(inserted).unwrap().inputs, vec![Some(effect)]);
        assert_eq!(graph.node(viewer).unwrap().inputs, vec![Some(inserted)]);
        assert_eq!(graph.node(write).unwrap().inputs, vec![Some(inserted)]);
        assert_eq!(graph.node(effect).unwrap().inputs, vec![Some(source)]);
        graph.validate().unwrap();
    }

    #[test]
    fn insertion_in_wire_supports_multiple_input_nodes() {
        let (mut graph, source, effect, viewer, _) = chain();
        let inserted = graph.add(NodeOp::Merge { operation: MergeOperation::Over, mix: 1.0, format_source: MergeFormatSource::B, swap: false }, "Merge").unwrap();
        graph.insert_into_connection(inserted, viewer, 0).unwrap();
        assert_eq!(graph.node(inserted).unwrap().inputs, vec![Some(effect), None]);
        assert_eq!(graph.node(viewer).unwrap().inputs, vec![Some(inserted)]);
        assert_eq!(graph.node(effect).unwrap().inputs, vec![Some(source)]);
        graph.validate().unwrap();
    }

    #[test]
    fn failed_splice_does_not_partially_change_graph() {
        let (mut graph, source, effect, viewer, _) = chain();
        let before = serde_json::to_value(&graph).unwrap();
        assert!(graph.insert_into_connection(effect, viewer, 0).is_err());
        assert_eq!(serde_json::to_value(&graph).unwrap(), before);
        assert_eq!(graph.node(effect).unwrap().inputs[0], Some(source));
    }
}

#[cfg(test)]
mod disabled_node_tests {
    use super::*;




    #[test]
    fn disabled_state_is_serialized_and_old_documents_default_to_enabled() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Exposure { stops: 1.0 }, "Effect").unwrap();
        graph.set_disabled(id, true).unwrap();
        let serialized = serde_json::to_value(&graph).unwrap();
        let restored: Graph = serde_json::from_value(serialized.clone()).unwrap();
        assert!(restored.node(id).unwrap().disabled);
        let mut previous = serialized;
        previous["nodes"][0].as_object_mut().unwrap().remove("disabled");
        let legacy: Graph = serde_json::from_value(previous).unwrap();
        assert!(!legacy.node(id).unwrap().disabled);
    }
    #[test]
    fn writer_old_json_defaults_to_forced_resolution() {
        let legacy = serde_json::json!({
            "kind": "write", "filename": "image.png", "first_frame": 1, "last_frame": 1,
            "frame_increment": 1, "roi_rows": 16,
        });
        let operation: NodeOp = serde_json::from_value(legacy).unwrap();
        assert!(matches!(operation, NodeOp::Write { force_resolution: true, renderable: false, .. }));
        let mut automatic = operation;
        if let NodeOp::Write { force_resolution, .. } = &mut automatic { *force_resolution = false; }
        let json = serde_json::to_value(&automatic).unwrap();
        assert_eq!(json["force_resolution"], false);
        let decoded: NodeOp = serde_json::from_value(json).unwrap();
        assert!(matches!(decoded, NodeOp::Write { force_resolution: false, renderable: false, .. }));
        let mut enabled = decoded.clone();
        if let NodeOp::Write { renderable, .. } = &mut enabled { *renderable = true; }
        let restored: NodeOp = serde_json::from_value(serde_json::to_value(&enabled).unwrap()).unwrap();
        assert!(matches!(restored, NodeOp::Write { renderable: true, .. }));
    }

}

mod context;
pub use context::{ContextFields, ContextNode};
mod script;
pub use script::{GraphInputAdapter, JsonGraphAdapter, PreparedGraph, RenderSettings};

#[cfg(test)]
mod pan_contract_tests {
    use super::*;

    #[test]
    fn pan_controls_bind_parameters_without_automation() {
        let op = NodeOp::pan_default();
        let descriptors = op.onscreen_controls();
        assert_eq!(descriptors.len(), 3);
        assert_eq!(descriptors.iter().map(|item| item.parameter.as_str()).collect::<Vec<_>>(), vec!["zoom_origin", "move", "zoom"]);
        assert!(matches!(&descriptors[0].kind, OnscreenControlKind::Point));
        assert!(matches!(&descriptors[1].kind, OnscreenControlKind::Point));
        let OnscreenControlKind::Slider { min, max } = &descriptors[2].kind else { panic!("Pan zoom should be a slider") };
        assert_eq!([*min, *max], [-10.0, 10.0]);
        assert_eq!(serde_json::to_value(&op).unwrap()["move"], serde_json::json!([0.0, 0.0]));
        assert_eq!(serde_json::to_value(&op).unwrap()["zoom"], serde_json::json!(1.0));
        assert_eq!(serde_json::to_value(&op).unwrap()["zoom_neutral"], serde_json::json!(1.0));
        assert!(serde_json::to_value(&op).unwrap().get("move_by").is_none());
        let mut invalid = op.clone();
        if let NodeOp::Pan { zoom, .. } = &mut invalid { *zoom = 10.01; }
        assert!(Graph::new().add(invalid, "Invalid Pan").is_err());
    }

    #[test]
    fn ofx_controls_description_roundtrips_with_old_projects() {
        let source = serde_json::json!({ "kind": "ofx", "plugin_identifier": "test", "plugin_path": "test.ofx", "inputs": 0, "parameters": { "amount": 0.5 } });
        let old: NodeOp = serde_json::from_value(source).unwrap();
        assert!(old.onscreen_controls().is_empty());
        let mut updated = old;
        if let NodeOp::Ofx { controls_description, .. } = &mut updated {
            *controls_description = r#"{"amount":["slider",[0,1]]}"#.into();
        }
        let stored = serde_json::to_value(&updated).unwrap();
        let restored: NodeOp = serde_json::from_value(stored).unwrap();
        assert!(matches!(&restored.onscreen_controls()[0].kind, OnscreenControlKind::Slider { .. }));
    }

    #[test]
    fn ofx_hidden_control_remains_in_serialized_parameter_values() {
        let source = serde_json::json!({
            "kind": "ofx",
            "plugin_identifier": "net.fxarena.openfx.Swirl",
            "plugin_path": "Arena.ofx",
            "inputs": 1,
            "parameters": { "amount": 452.4, "openmp": true, "vpixel": 1 },
            "controls_description": "{\"amount\":[\"slider\",[-780,780]],\"openmp\":\"hidden\",\"vpixel\":\"hidden\"}"
        });
        let op: NodeOp = serde_json::from_value(source).unwrap();
        assert_eq!(op.onscreen_controls().len(), 1);
        let saved = serde_json::to_value(&op).unwrap();
        assert_eq!(saved["parameters"]["openmp"], serde_json::json!(true));
        assert_eq!(saved["parameters"]["vpixel"], serde_json::json!(1));
        let restored: NodeOp = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.onscreen_controls().len(), 1);
    }

    #[test]
    fn invalid_ofx_control_descriptions_remain_serializable_and_draw_nothing() {
        let original = serde_json::json!({
            "kind": "ofx",
            "plugin_identifier": "example",
            "plugin_path": "example.ofx",
            "inputs": 1,
            "parameters": { "amount": 0.3 },
            "controls_description": "{ invalid json"
        });
        let op: NodeOp = serde_json::from_value(original).unwrap();
        assert!(op.onscreen_controls().is_empty());
        let mut graph = Graph::new();
        assert!(graph.add(op.clone(), "OFX with invalid controls").is_ok());
        let stored = serde_json::to_value(&op).unwrap();
        assert_eq!(stored["controls_description"], "{ invalid json");
        let restored: NodeOp = serde_json::from_value(stored).unwrap();
        assert!(restored.onscreen_controls().is_empty());
        let mut repaired = restored;
        if let NodeOp::Ofx { controls_description, .. } = &mut repaired {
            *controls_description = r#"{"amount":["slider",[0,1]]}"#.into();
        }
        assert_eq!(repaired.onscreen_controls().len(), 1);
        if let NodeOp::Ofx { controls_description, .. } = &mut repaired {
            *controls_description = r#"{"amount":"point"}"#.into();
        }
        assert!(repaired.onscreen_controls().is_empty());
    }

    #[test]
    fn old_pan_values_preserve_their_original_zoom_curve() {
        let legacy: NodeOp = serde_json::from_value(serde_json::json!({"kind": "pan", "zoom_origin": [0.0, 0.0], "zoom": 0.0, "move": [0.0, 0.0]})).unwrap();
        let NodeOp::Pan { zoom: old_zoom, zoom_neutral: old_neutral, .. } = legacy else { unreachable!() };
        assert_eq!((old_zoom, old_neutral), (0.0, 0.0));
        let NodeOp::Pan { zoom: new_zoom, zoom_neutral: new_neutral, .. } = NodeOp::pan_default() else { unreachable!() };
        assert_eq!((new_zoom, new_neutral), (1.0, 1.0));
    }

    #[test]
    fn pan_is_single_input_raster_source_and_serializes() {
        let mut graph = Graph::new();
        let pan = graph.add(NodeOp::pan_default(), "Pan").unwrap();
        assert_eq!(graph.node(pan).unwrap().inputs.len(), 1);
        assert_eq!(graph.node(pan).unwrap().outputs[0].name, "raster");
        let serialized = serde_json::to_value(&graph).unwrap();
        let restored: Graph = serde_json::from_value(serialized).unwrap();
        assert!(matches!(restored.node(pan).unwrap().op, NodeOp::Pan { .. }));
    }
    #[test]
    fn old_merge_json_defaults_to_background_format() {
        let old = serde_json::json!({"kind":"merge", "operation":"over", "mix":1.0});
        let parsed: NodeOp = serde_json::from_value(old).unwrap();
        assert!(matches!(parsed, NodeOp::Merge { format_source: MergeFormatSource::B, .. }));
        let changed = NodeOp::Merge { operation: MergeOperation::Over, mix: 1.0, format_source: MergeFormatSource::A, swap: false };
        assert_eq!(serde_json::to_value(changed).unwrap()["format_source"], "a");
    }

}


#[cfg(test)]
mod ofx_descriptor_tests {
    use super::*;

    #[test]
    fn old_ofx_node_without_input_names_or_choice_metadata_deserializes() {
        let value = serde_json::json!({"kind":"ofx","plugin_identifier":"example","plugin_path":"example.ofx","inputs":1,"parameters":{"pixel":2},"parameter_layout":[{"name":"pixel","parameter_type":"OfxParamTypeChoice"}]});
        let op: NodeOp = serde_json::from_value(value).expect("legacy OFX node");
        assert_eq!(op.input_name(0), "Source");
        let NodeOp::Ofx { parameter_layout, .. } = op else { panic!("expected OFX node") };
        assert!(parameter_layout[0].choice_options.is_empty());
    }

    #[test]
    fn multi_input_names_follow_the_plugin_clip_description() {
        let op = NodeOp::Ofx { plugin_identifier: "example".into(), plugin_path: "example.ofx".into(), inputs: 2, input_names: vec!["Foreground".into(), "Background".into()], parameter_layout: Vec::new(), parameters: Default::default(), controls_description: String::new() };
        assert_eq!(op.input_name(0), "Foreground");
        assert_eq!(op.input_name(1), "Background");
    }
}

#[cfg(test)]
mod container_graph_tests {
    use super::*;

    #[test]
    fn container_ports_track_internal_nodes_and_preserve_links_by_identity() {
        let mut root = Graph::new();
        let source = root.add(NodeOp::ImageInput, "Source").unwrap();
        let container = root.add(new_container_operation(), "Group").unwrap();
        let sink = root.add(NodeOp::Output, "Sink").unwrap();
        root.connect(source, container, 0).unwrap();
        root.connect(container, sink, 0).unwrap();
        let mut inner = root.scoped(&[container]).unwrap();
        let input = inner.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerInput { .. })).unwrap().id;
        let secondary = inner.add(NodeOp::ContainerOutput { index: 1 }, "Beauty").unwrap();
        inner.connect(input, secondary, 0).unwrap();
        root.update_container(&[container], inner).unwrap();
        assert_eq!(root.node(container).unwrap().outputs.len(), 2);
        assert_eq!(root.node(container).unwrap().outputs[1].name, "Beauty");
        root.connect_output(container, 1, sink, 0).unwrap();
        let mut inner = root.scoped(&[container]).unwrap();
        let first = inner.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerOutput { index: 0 })).unwrap().id;
        inner.remove(first).unwrap();
        root.update_container(&[container], inner).unwrap();
        assert_eq!(root.node(container).unwrap().outputs.len(), 1);
        assert_eq!(root.node(container).unwrap().outputs[0].name, "Beauty");
        assert_eq!(root.node(sink).unwrap().inputs[0], Some(container));
        assert_eq!(root.node(sink).unwrap().input_outputs[0], 0);
        let mut inner = root.scoped(&[container]).unwrap();
        assert!(inner.remove(secondary).is_err());
        root.validate().unwrap();
    }

    #[test]
    fn nested_container_is_serializable_and_editable_in_scope() {
        let mut root = Graph::new();
        let outer = root.add(new_container_operation(), "Outer").unwrap();
        let mut inner = root.scoped(&[outer]).unwrap();
        let nested = inner.add(new_container_operation(), "Inner").unwrap();
        let input = inner.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerInput { .. })).unwrap().id;
        let output = inner.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerOutput { .. })).unwrap().id;
        inner.connect(input, nested, 0).unwrap();
        inner.connect(nested, output, 0).unwrap();
        root.update_container(&[outer], inner).unwrap();
        let mut deepest = root.scoped(&[outer, nested]).unwrap();
        let extra = deepest.add(NodeOp::Invert, "Effect").unwrap();
        let source = deepest.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerInput { .. })).unwrap().id;
        let output = deepest.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerOutput { .. })).unwrap().id;
        deepest.connect(source, extra, 0).unwrap();
        deepest.connect(extra, output, 0).unwrap();
        root.update_container(&[outer, nested], deepest).unwrap();
        let copy: Graph = serde_json::from_value(serde_json::to_value(&root).unwrap()).unwrap();
        copy.validate().unwrap();
        assert!(copy.scoped(&[outer, nested]).unwrap().node(extra).is_some());
    }
}

#[cfg(test)]
mod node_dynamic_parameters_tests {
    use super::*;

    #[test]
    fn ramp_stop_parameters_track_actual_vertex_count_and_apply_independently() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::ramp_default(), "Ramp").unwrap();
        let node = graph.node(id).unwrap();
        let params = node.parameter_values_at(1);
        assert!(params.contains_key("point_1") && params.contains_key("rgba_2"));
        assert!(!params.contains_key("point_3"));
        let op = override_operation(&node.op, &std::collections::BTreeMap::from([("rgba_2".into(), serde_json::json!([0.1, 0.3, 0.7, 0.5]))])).unwrap();
        assert!(matches!(op, NodeOp::Ramp { gradient, .. } if gradient.end.rgba == [0.1, 0.3, 0.7, 0.5]));
        assert!(override_operation(&node.op, &std::collections::BTreeMap::from([("rgba_3".into(), serde_json::json!([1, 1, 1, 1]))])).is_err());
    }

    #[test]
    fn polycurve_parameters_are_unique_and_removed_with_blocks() {
        let mut graph = Graph::new();
        let mut op = NodeOp::poly_curve_default();
        if let NodeOp::PolyCurve { extra_curves, .. } = &mut op { extra_curves.push(PolyCurveLayer::default()); }
        let id = graph.add(op, "PolyCurve").unwrap();
        let node = graph.node(id).unwrap();
        let params = node.parameter_values_at(1);
        assert!(params.contains_key("point_1_1") && params.contains_key("point_2_1") && params.contains_key("stroke_width_2"));
        assert!(!params.contains_key("point_3_1"));
        let op = override_operation(&node.op, &std::collections::BTreeMap::from([("point_2_1".into(), serde_json::json!([240.0, 320.0]))])).unwrap();
        assert!(matches!(op, NodeOp::PolyCurve { extra_curves, .. } if extra_curves[0].curve.vertices[0].point == [240.0, 320.0]));
    }
}

#[cfg(test)]
mod preset_animation_tests {
    use super::*;

    #[test]
    fn preset_updates_existing_key_without_erasing_the_track() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Exposure { stops: 0.0 }, "Exposure").unwrap();
        let mut node = graph.node(id).unwrap().clone();
        node.animation.insert("stops".into(), std::collections::BTreeMap::from([(1, serde_json::json!(0.0)), (10, serde_json::json!(10.0))]));
        let selected = std::collections::BTreeMap::from([("stops".into(), serde_json::json!(2.5))]);
        let edited = node.with_preset_values(&selected, 10).unwrap();
        assert_eq!(edited.animation["stops"][&1], serde_json::json!(0.0));
        assert_eq!(edited.animation["stops"][&10], serde_json::json!(2.5));
        assert_eq!(edited.parameter_values_at(10)["stops"], serde_json::json!(2.5));
    }

    #[test]
    fn preset_adds_key_to_animated_parameter_and_leaves_others_alone() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Exposure { stops: 0.0 }, "Exposure").unwrap();
        let mut node = graph.node(id).unwrap().clone();
        node.animation.insert("stops".into(), std::collections::BTreeMap::from([(1, serde_json::json!(0.0)), (10, serde_json::json!(10.0))]));
        let edited = node.with_preset_values(&std::collections::BTreeMap::from([("stops".into(), serde_json::json!(7.0))]), 5).unwrap();
        assert_eq!(edited.animation["stops"].len(), 3);
        assert_eq!(edited.animation["stops"][&5], serde_json::json!(7.0));
        assert_eq!(edited.animation["stops"][&10], serde_json::json!(10.0));
        let unknown = std::collections::BTreeMap::from([("missing".into(), serde_json::json!(4))]);
        assert_eq!(edited.with_preset_values(&unknown, 5).unwrap().animation, edited.animation);
    }
}

#[cfg(test)]
mod craft_patterns_graph_tests {
    use super::*;

    #[test]
    fn pattern_and_vector_nodes_follow_fractional_context_time() {
        let mut graph = Graph::new();
        let scalar = graph.add(NodeOp::pattern_default(), "Pattern").unwrap();
        let vector = graph.add(NodeOp::vector_field_default(), "Vector").unwrap();
        let context = ContextNode::new(17, 17.25, Default::default()).unwrap();
        for id in [scalar, vector] {
            assert_eq!(graph.node(id).unwrap().bindings.get("time").map(String::as_str), Some("$time"));
            let resolved = graph.resolved_operation(id, 17, &context).unwrap();
            let time = match resolved {
                NodeOp::Pattern { settings } | NodeOp::VectorField { settings, .. } => settings.time,
                _ => unreachable!(),
            };
            assert_eq!(time, 17.25);
        }
    }

    #[test]
    fn cleared_context_time_binding_survives_graph_and_script_reload() {
        for op in [NodeOp::pattern_default(), NodeOp::vector_field_default()] {
            let mut graph = Graph::new();
            let id = graph.add(op, "Field").unwrap();
            assert_eq!(graph.node(id).unwrap().bindings.get("time").map(String::as_str), Some("$time"));
            graph.set_binding(id, "time", "").unwrap();
            assert!(!graph.node(id).unwrap().bindings.contains_key("time"));
            let saved = serde_json::to_value(&graph).unwrap();
            assert!(saved["nodes"][0].get("bindings").is_none());
            let loaded: Graph = serde_json::from_value(saved).unwrap();
            assert!(!loaded.node(id).unwrap().bindings.contains_key("time"));
            let render = RenderSettings::for_output(id, 32, 32);
            let script = PreparedGraph::new(loaded, render).unwrap();
            let restored = JsonGraphAdapter.prepare_value(serde_json::to_value(&script).unwrap()).unwrap();
            assert!(!restored.graph.node(id).unwrap().bindings.contains_key("time"));
        }
    }

    #[test]
    fn saved_explicit_binding_still_survives_graph_reload() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::vector_field_default(), "Vector").unwrap();
        graph.set_binding(id, "time", "$time").unwrap();
        let restored: Graph = serde_json::from_value(serde_json::to_value(&graph).unwrap()).unwrap();
        assert_eq!(restored.node(id).unwrap().bindings.get("time").map(String::as_str), Some("$time"));
    }

    #[test]
    fn pattern_field_connects_to_color_mask_and_vector_field_to_displace() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::Background { rgba: [1.0, 1.0, 1.0, 1.0], width: 64, height: 64 }, "Source").unwrap();
        let mask = graph.add(NodeOp::pattern_default(), "Mask").unwrap();
        let vector = graph.add(NodeOp::vector_field_default(), "Vector XY").unwrap();
        let grade = graph.add(NodeOp::grade_default(), "Grade").unwrap();
        let displace = graph.add(NodeOp::displace_default(), "Displace").unwrap();
        graph.connect(source, grade, 0).unwrap();
        graph.connect(mask, grade, 1).unwrap();
        graph.connect(grade, displace, 0).unwrap();
        graph.connect(vector, displace, 1).unwrap();
        graph.validate().unwrap();
        assert_eq!(graph.node(mask).unwrap().inputs.len(), 0);
        assert_eq!(graph.node(vector).unwrap().inputs.len(), 0);
        assert_eq!(graph.node(displace).unwrap().op.input_name(1), "Vector Field");
    }
}

#[cfg(test)]
mod channel_math_graph_contract_tests {
    use super::*;

    #[test]
    fn channel_math_has_three_named_inputs_and_serializes() {
        let op = NodeOp::channel_math_default();
        assert_eq!(op.input_count(), 3);
        assert_eq!(op.input_name(0), "A");
        assert_eq!(op.input_name(1), "B");
        assert_eq!(op.input_name(2), "Mask");
        let json = serde_json::to_value(&op).unwrap();
        assert_eq!(json["kind"], "channel_math");
        assert_eq!(json["modes"], serde_json::json!(["a", "a", "a", "a"]));
        let restored: NodeOp = serde_json::from_value(json).unwrap();
        assert_eq!(restored, op);
        let mut graph = Graph::new();
        let id = graph.add(restored, "ChannelMath").unwrap();
        assert_eq!(graph.node(id).unwrap().inputs.len(), 3);
    }

    #[test]
    fn new_merge_operation_deserializes_without_changing_legacy_over() {
        let old = serde_json::json!({"kind":"merge", "operation":"over", "mix":1.0});
        assert!(matches!(serde_json::from_value::<NodeOp>(old).unwrap(), NodeOp::Merge { operation: MergeOperation::Over, .. }));
        let new = serde_json::json!({"kind":"merge", "operation":"on_top", "mix":1.0});
        assert!(matches!(serde_json::from_value::<NodeOp>(new).unwrap(), NodeOp::Merge { operation: MergeOperation::OnTop, .. }));
        assert_eq!(serde_json::to_value(MergeOperation::Transient).unwrap(), "transient");
        assert_eq!(serde_json::from_str::<MergeOperation>("\"transient\"").unwrap(), MergeOperation::Transient);
    }
}

#[cfg(test)]
mod curve_select_regressions {
    use super::*;

    #[test]
    fn selectors_preserve_named_curve_bundles_without_mutation() {
        use craft_nurbs::{color::Paint, geom::Affine, model::{Appearance, Curve, StrokeStyle}};
        let path = PolyData::default().native_path([1.0; 4]).unwrap();
        let curve = Curve { path, xf: Affine::IDENTITY, appearance: Appearance { fill: Paint::None, stroke: StrokeStyle::new(Paint::None, 0.0) }, colored: None, opacity: 1.0, visible: true };
        let mut a = CurveFile::new(curve.clone());
        let mut b = CurveFile::new(curve);
        a.curves[0].name = "Body".into();
        b.curves[0].name = "Eyes".into();
        let files = vec![a.clone(), b.clone()];
        assert_eq!(native_curve_name(&files[0]), "Body");
        assert_eq!(select_native_curves(&files, &["Eyes".into()]), vec![a]);
        assert!(select_native_curves(&files, &["Body".into(), "Eyes".into()]).is_empty());
        assert_eq!(select_native_curves(&files, &[]), files);
    }

    #[test]
    fn external_source_and_filter_round_trip_name_selections() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::ExternalSource { excluded: vec!["eye".into()] }, "layer").unwrap();
        let filter = graph.add(NodeOp::CurveSelect { excluded: vec!["mouth".into()] }, "pick").unwrap();
        graph.connect_output(source, 2, filter, 0).unwrap();
        let restored: Graph = serde_json::from_value(serde_json::to_value(&graph).unwrap()).unwrap();
        assert!(matches!(&restored.node(source).unwrap().op, NodeOp::ExternalSource { excluded } if excluded == &["eye"]));
        assert!(matches!(&restored.node(filter).unwrap().op, NodeOp::CurveSelect { excluded } if excluded == &["mouth"]));
        assert_eq!(restored.node(filter).unwrap().outputs[0].kind, OutputKind::Curve);
        // Existing scripts whose ExternalSource is a unit object remain readable.
        let old: NodeOp = serde_json::from_value(serde_json::json!({"kind":"external_source"})).unwrap();
        assert!(matches!(old, NodeOp::ExternalSource { excluded } if excluded.is_empty()));
    }
}

#[cfg(test)]
mod particle_render_backward_compatibility {
    use super::*;

    #[test]
    fn legacy_one_input_particle_render_gains_optional_raster_socket() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::particle_render_default(), "Particles").unwrap();
        let mut value = serde_json::to_value(&graph).unwrap();
        let node = value["nodes"].as_array_mut().unwrap().iter_mut().find(|node| node["id"].as_u64() == Some(id)).unwrap();
        node["inputs"].as_array_mut().unwrap().pop();
        node["input_outputs"].as_array_mut().unwrap().pop();
        node["op"].as_object_mut().unwrap().remove("operation");
        let restored: Graph = serde_json::from_value(value).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.node(id).unwrap().inputs.len(), 2);
        assert!(restored.node(id).unwrap().inputs[1].is_none());
        assert_eq!(restored.node(id).unwrap().op.input_name(1), "Background raster (optional)");
        assert!(matches!(&restored.node(id).unwrap().op, NodeOp::ParticleRender { operation: MergeOperation::Over, .. }));
    }
}

#[cfg(test)]
mod data_node_revision_tests {
    use super::*;

    #[test]
    fn data_merge_resizes_inputs_and_serializes() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::data_merge_default(), "DataMerge").unwrap();
        graph.set_op(id, NodeOp::DataMerge { inputs: 4 }).unwrap();
        assert_eq!(graph.node(id).unwrap().inputs.len(), 4);
        let restored: Graph = serde_json::from_str(&serde_json::to_string(&graph).unwrap()).unwrap();
        assert_eq!(restored.node(id).unwrap().inputs.len(), 4);
    }

    #[test]
    fn named_points_store_rgba_and_validate_unique_names() {
        let point = NodeOp::point_default();
        assert!(point.validate().is_ok());
        let restored: NodeOp = serde_json::from_str(&serde_json::to_string(&point).unwrap()).unwrap();
        assert!(matches!(restored, NodeOp::Point { points } if points.len() == 1 && points[0].rgba == [1.0; 4]));
    }
}
