#![forbid(unsafe_code)]

use composition_core::NodeOp;
use composition_node_api::{NodeKernel, OutputDescription, RasterFormat, raster_output, Packet, RenderRequest, UpstreamRequests};
use composition_core::Node;
use composition_node_io::{ReadKernel, ExternalSourceKernel, CurveSelectKernel, ViewerKernel, WriteKernel};
use composition_node_basic::BasicKernel;
use composition_node_pan::{PanKernel, TransformKernel};
use composition_node_grade::GradeKernel;
use composition_node_color_correct::ColorCorrectKernel;
use composition_node_merge::{ChannelMathKernel, MergeKernel, RasterMixKernel, RasterFxKernel};
use composition_node_invert::InvertKernel;
use composition_node_exposure::ExposureKernel;
use composition_node_ofx::OfxKernel;
use std::collections::HashMap;
use std::sync::Arc;

struct TemporalKernel;

impl NodeKernel for TemporalKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        node.outputs.iter().map(|port| raster_output(&port.name, RasterFormat::rgba32f(None))).collect()
    }
    fn evaluate(&self, _node: &Node, _output: usize, _request: RenderRequest, _upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        Err("Push/Pull must be evaluated by composition-engine packet executor".into())
    }
}

#[derive(Clone, Default)]
pub struct NodeRegistry {
    kernels: HashMap<&'static str, Arc<dyn NodeKernel>>,
    parallel_builtin: bool,
}

impl NodeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn builtin() -> Self {
        let mut registry = Self::new();
        let read: Arc<dyn NodeKernel> = Arc::new(ReadKernel);
        let basic: Arc<dyn NodeKernel> = Arc::new(BasicKernel);
        for kind in ["read", "image_input", "container_input"] {
            registry.register(kind, Arc::clone(&read));
        }
        for kind in ["background", "checkerboard", "pattern", "vector_field", "displace", "solid", "blur", "fit", "crop", "shape", "ramp", "poly_curve", "curve_region", "sdf_meta", "placeholder", "container", "particle_emit", "particle_simulate", "particle_modify", "particle_render", "data_filter", "data_merge", "point"] {
            registry.register(kind, Arc::clone(&basic));
        }
        registry.register("external_source", Arc::new(ExternalSourceKernel));
        registry.register("curve_select", Arc::new(CurveSelectKernel));
        let temporal: Arc<dyn NodeKernel> = Arc::new(TemporalKernel);
        registry.register("push", Arc::clone(&temporal));
        registry.register("pull", temporal);
        registry.register("pan", Arc::new(PanKernel));
        registry.register("transform", Arc::new(TransformKernel));
        registry.register("viewer", Arc::new(ViewerKernel));
        registry.register("write", Arc::new(WriteKernel));
        registry.register("output", Arc::new(WriteKernel));
        registry.register("container_output", Arc::new(WriteKernel));
        registry.register("invert", Arc::new(InvertKernel));
        registry.register("exposure", Arc::new(ExposureKernel));
        registry.register("ofx", Arc::new(OfxKernel::default()));
        registry.register("grade", Arc::new(GradeKernel));
        registry.register("color_correct", Arc::new(ColorCorrectKernel));
        let merge: Arc<dyn NodeKernel> = Arc::new(MergeKernel);
        registry.register("merge", Arc::clone(&merge));
        registry.register("channel_math", Arc::new(ChannelMathKernel));
        registry.register("raster_mix", Arc::new(RasterMixKernel));
        let raster_fx: Arc<dyn NodeKernel> = Arc::new(RasterFxKernel);
        for kind in ["channel_shuffle", "alpha_mult", "flip", "four_points", "symmetry", "line"] { registry.register(kind, Arc::clone(&raster_fx)); }
        registry.register("over", merge);
        registry.parallel_builtin = true;
        registry
    }

    pub fn register(&mut self, kind: &'static str, kernel: Arc<dyn NodeKernel>) {
        self.parallel_builtin = false;
        self.kernels.insert(kind, kernel);
    }

    pub fn fresh_scope(&self) -> Self {
        let mut cloned = self.clone();
        cloned.register("ofx", Arc::new(OfxKernel::default()));
        cloned.parallel_builtin = self.parallel_builtin;
        cloned
    }

    pub fn supports_builtin_parallelism(&self) -> bool { self.parallel_builtin }

    pub fn invalidate(&self) { for kernel in self.kernels.values() { kernel.invalidate(); } }

    pub fn get(&self, op: &NodeOp) -> Option<&Arc<dyn NodeKernel>> {
        self.kernels.get(kind(op))
    }
}

pub fn kind(op: &NodeOp) -> &'static str {
    match op {
        NodeOp::Solid { .. } => "solid",
        NodeOp::Blur { .. } => "blur",
        NodeOp::Background { .. } => "background",
        NodeOp::Checkerboard { .. } => "checkerboard",
        NodeOp::Pattern { .. } => "pattern",
        NodeOp::VectorField { .. } => "vector_field",
        NodeOp::Displace { .. } => "displace",
        NodeOp::Fit { .. } => "fit",
        NodeOp::Pan { .. } => "pan",
        NodeOp::Transform { .. } => "transform",
        NodeOp::Crop { .. } => "crop",
        NodeOp::Shape { .. } => "shape",
        NodeOp::Ramp { .. } => "ramp",
        NodeOp::PolyCurve { .. } => "poly_curve",
        NodeOp::CurveRegion { .. } => "curve_region",
        NodeOp::SdfMeta { .. } => "sdf_meta",
        NodeOp::ImageInput => "image_input",
        NodeOp::ExternalSource { .. } => "external_source",
        NodeOp::CurveSelect { .. } => "curve_select",
        NodeOp::Read { .. } => "read",
        NodeOp::Exposure { .. } => "exposure",
        NodeOp::AnimCurve { .. } => "anim_curve",
        NodeOp::Invert => "invert",
        NodeOp::Grade { .. } => "grade",
        NodeOp::ColorCorrect { .. } => "color_correct",
        NodeOp::Over => "over",
        NodeOp::Merge { .. } => "merge",
        NodeOp::ChannelMath { .. } => "channel_math",
        NodeOp::RasterMix { .. } => "raster_mix",
        NodeOp::ChannelShuffle { .. } => "channel_shuffle",
        NodeOp::AlphaMult { .. } => "alpha_mult",
        NodeOp::Flip { .. } => "flip",
        NodeOp::FourPoints { .. } => "four_points",
        NodeOp::Symmetry { .. } => "symmetry",
        NodeOp::Line { .. } => "line",
        NodeOp::DataFilter { .. } => "data_filter",
        NodeOp::DataMerge { .. } => "data_merge",
        NodeOp::Point { .. } => "point",
        NodeOp::ParticleEmit { .. } => "particle_emit",
        NodeOp::ParticleSimulate { .. } => "particle_simulate",
        NodeOp::ParticleModify { .. } => "particle_modify",
        NodeOp::ParticleRender { .. } => "particle_render",
        NodeOp::Push { .. } => "push",
        NodeOp::Pull { .. } => "pull",
        NodeOp::Viewer => "viewer",
        NodeOp::Output => "output",
        NodeOp::Write { .. } => "write",
        NodeOp::Placeholder { .. } => "placeholder",
        NodeOp::Ofx { .. } => "ofx",
        NodeOp::Container { .. } => "container",
        NodeOp::ContainerInput { .. } => "container_input",
        NodeOp::ContainerOutput { .. } => "container_output",
    }
}

#[cfg(test)]
mod particle_registry_tests {
    use super::{kind, NodeRegistry};
    use composition_core::{NodeOp, ParticleDensity, ParticleEmitterSource, ParticleRenderMode};

    struct EmptyInputs;
    impl composition_node_api::UpstreamRequests for EmptyInputs {
        fn input(&self, _slot: usize, _request: composition_node_api::RenderRequest) -> Result<std::sync::Arc<composition_node_api::Packet>, String> {
            Err("unexpected upstream request".into())
        }
        fn external(&self, _node: u64, _request: composition_node_api::RenderRequest) -> Result<Option<std::sync::Arc<composition_node_api::Packet>>, String> {
            Ok(None)
        }
        fn input_output_description(&self, _slot: usize) -> Result<Option<composition_node_api::OutputDescription>, String> {
            Ok(None)
        }
    }

    #[test]
    fn registered_particle_kernel_actually_emits_a_packet() {
        let mut graph = composition_core::Graph::new();
        let id = graph.add(NodeOp::particle_emit_default(), "Particle Emit").unwrap();
        let node = graph.node(id).unwrap();
        let kernel = NodeRegistry::builtin();
        let packet = kernel.get(&node.op).expect("particle kernel must be registered")
            .evaluate(node, 0, composition_node_api::RenderRequest {
                frame: 1,
                canvas: (640, 360),
                region: composition_node_api::Region { x: 0, y: 0, width: 1, height: 1 },
            }, &EmptyInputs).expect("particle kernel must execute, not just register");
        assert_eq!(packet.particles().expect("particle channel").particles.len(), 16);
    }

    #[test]
    fn particle_nodes_route_to_builtin_kernel() {
        let nodes = [
            (NodeOp::ParticleEmit {
                source: ParticleEmitterSource::Point,
                source_name: String::new(),
                system_name: "Smoke".into(),
                rate: 4, seed: 1, speed: 0.0, direction: 0.0, spread: 0.0,
                lifetime: 5.0, size: 1.0, acceleration: [0.0; 2], color: [1.0; 4],
                transform: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                region: [0, 0, 1, 1], density: ParticleDensity::Alpha,
            }, "particle_emit"),
            (NodeOp::ParticleSimulate { time_step: 1.0, substeps: 1, acceleration: [0.0; 2] }, "particle_simulate"),
            (NodeOp::particle_modify_default(), "particle_modify"),
            (NodeOp::ParticleRender { mode: ParticleRenderMode::Points, size_scale: 1.0, velocity_scale: 1.0, circle_falloff: 0.0, streak_falloff: 0.0, streak_center: 0.75, operation: composition_core::MergeOperation::Over, apply_to_input: true, fallback_width: 1920, fallback_height: 1080 }, "particle_render"),
        ];
        let registry = NodeRegistry::builtin();
        for (op, expected) in nodes {
            assert_eq!(kind(&op), expected);
            assert!(registry.get(&op).is_some(), "{expected} must resolve to a kernel");
        }
    }
}
