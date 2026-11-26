use composition_core::{Graph, NodeOp, PreparedGraph, RenderSettings};
use composition_engine::{FrameSources, RenderEngine, RenderEvent};
use std::sync::Arc;

fn main() {
    let mut graph = Graph::new();
    let output = graph.add(NodeOp::Background { rgba: [0.2, 0.3, 0.4, 1.0], width: 1920, height: 1080 }, "Background").expect("valid graph");
    let engine = RenderEngine::new();
    let prepared = PreparedGraph::new(graph, RenderSettings::for_output(output, 640, 360)).expect("valid render settings");
    for event in engine.submit(Arc::new(prepared), Arc::new(FrameSources::default())) {
        match event {
            RenderEvent::Stripe(stripe) => println!("revision={} y={} rows={}", stripe.revision, stripe.region.y, stripe.region.height),
            RenderEvent::Completed { revision } => println!("completed revision={revision}"),
            RenderEvent::Cancelled { revision } => println!("cancelled revision={revision}"),
            RenderEvent::Failed { revision, reason } => eprintln!("failed revision={revision}: {reason}"),
        }
    }
}
