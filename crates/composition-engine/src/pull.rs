use composition_core::{ContextNode, FitAlign, FitMode, Graph, MergeFormatSource, Node, NodeId, NodeOp, Pixel, PreparedGraph, RenderSettings};
use composition_node_basic::BasicKernel;
use composition_node_api::NodeKernel;
use composition_node_api::{raster_output, Channel, ChannelContract, ChannelDescription, ChannelOrigin, ChannelModification, DirtyStamp, ExternalSink, ExternalSource, OutputDescription, Packet, Raster, RasterFormat, Region, RenderRequest, UpstreamRequests, ViewerSink, DIRTY_CHANNEL, RASTER_CHANNEL, NATIVE_CURVES_CHANNEL, RasterInfo};
use composition_node_registry::NodeRegistry;
use craft_nurbs::color::cms;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, Weak, OnceLock};
use std::time::Instant;

#[path = "deferred.rs"]
mod deferred;

const DEFAULT_CACHE_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_CACHE_ENTRIES: usize = 512;

#[derive(Clone, Copy, Debug, Default)]
pub struct NodeExecutionStats {
    pub executions: u64,
    pub cache_hits: u64,
    pub inclusive_ns: u128,
}

// Local node IDs are only unique within a container instance.
type ScopedStats = HashMap<(i32, Vec<NodeId>, NodeId), NodeExecutionStats>;
pub type NodeDiagnosticsByScope = HashMap<Vec<NodeId>, HashMap<NodeId, NodeExecutionStats>>;
static GLOBAL_DIAGNOSTICS: OnceLock<Mutex<ScopedStats>> = OnceLock::new();

pub fn scoped_node_diagnostics_for_frame(frame: i32) -> NodeDiagnosticsByScope {
    let mut result = NodeDiagnosticsByScope::new();
    if let Some(store) = GLOBAL_DIAGNOSTICS.get() {
        for ((observed, scope, node), stats) in store.lock().unwrap_or_else(|error| error.into_inner()).iter() {
            if *observed == frame { result.entry(scope.clone()).or_default().insert(*node, *stats); }
        }
    }
    result
}

pub fn node_diagnostics_for_frame(frame: i32) -> HashMap<NodeId, NodeExecutionStats> {
    scoped_node_diagnostics_for_frame(frame).remove(&Vec::<NodeId>::new()).unwrap_or_default()
}

pub fn clear_node_diagnostics_for_frame(frame: i32) {
    if let Some(store) = GLOBAL_DIAGNOSTICS.get() {
        store.lock().unwrap_or_else(|error| error.into_inner()).retain(|(observed_frame, _, _), _| *observed_frame != frame);
    }
}

struct NodeTimer<'a> {
    executor: &'a PacketExecutor,
    node: NodeId,
    frame: i32,
    start: Instant,
}

impl Drop for NodeTimer<'_> {
    fn drop(&mut self) {
        self.executor.note_execution(self.frame, self.node, self.start.elapsed().as_nanos());
    }
}


thread_local! {
    static ACTIVE_EVALUATIONS: RefCell<HashSet<(usize, NodeId, usize, i32)>> = RefCell::new(HashSet::new());
}

struct ActiveEvaluation((usize, NodeId, usize, i32));
impl ActiveEvaluation {
    fn enter(key: (usize, NodeId, usize, i32)) -> Result<Self, String> {
        if !ACTIVE_EVALUATIONS.with(|active| {
            let mut active = active.borrow_mut();
            if active.contains(&key) { false }
            else { active.insert(key) }
        }) {
            return Err(format!("temporal feedback cycle at node {} frame {}", key.1, key.3));
        }
        Ok(Self(key))
    }
}
impl Drop for ActiveEvaluation {
    fn drop(&mut self) { ACTIVE_EVALUATIONS.with(|active| { active.borrow_mut().remove(&self.0); }); }
}


#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    node: NodeId,
    output: usize,
    frame: i32,
    region: Region,
    canvas: (u32, u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub entries: usize,
    pub bytes: usize,
}

struct PacketCache {
    items: HashMap<CacheKey, Arc<Packet>>,
    order: VecDeque<CacheKey>,
    bytes: usize,
    hits: u64,
    misses: u64,
    max_bytes: usize,
    max_entries: usize,
}

impl PacketCache {
    fn new(max_bytes: usize, max_entries: usize) -> Self {
        Self { items: HashMap::new(), order: VecDeque::new(), bytes: 0, hits: 0, misses: 0, max_bytes, max_entries }
    }

    fn get(&mut self, key: &CacheKey) -> Option<Arc<Packet>> {
        if let Some(value) = self.items.get(key).cloned() {
            self.hits += 1;
            self.order.retain(|stored| stored != key);
            self.order.push_back(*key);
            Some(value)
        } else {
            self.misses += 1;
            None
        }
    }

    fn insert(&mut self, key: CacheKey, value: Arc<Packet>) {
        let size = value.bytes_estimate();
        if self.max_entries == 0 || size > self.max_bytes {
            return;
        }
        if self.items.contains_key(&key) {
            return;
        }
        while !self.order.is_empty() && (self.items.len() >= self.max_entries || self.bytes.saturating_add(size) > self.max_bytes) {
            if let Some(old) = self.order.pop_front() {
                if let Some(removed) = self.items.remove(&old) {
                    self.bytes = self.bytes.saturating_sub(removed.bytes_estimate());
                }
            }
        }
        self.bytes = self.bytes.saturating_add(size);
        self.order.push_back(key);
        self.items.insert(key, value);
    }

    fn invalidate_node(&mut self, node: NodeId, output: Option<usize>, frame: Option<i32>, region: Option<Region>) {
        self.items.retain(|key, _| key.node != node || output.is_some_and(|index| index != key.output) || frame.is_some_and(|index| index != key.frame) || region.is_some_and(|changed| !overlaps(changed, key.region)));
        self.order.retain(|key| self.items.contains_key(key));
        self.bytes = self.items.values().map(|value| value.bytes_estimate()).sum();
    }

    fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.bytes = 0;
    }

    fn stats(&self) -> CacheStats {
        CacheStats { hits: self.hits, misses: self.misses, entries: self.items.len(), bytes: self.bytes }
    }
}

/// A change to one named node output, propagated through connected inputs.
/// `output=None` identifies a terminal endpoint such as Viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputDirty {
    pub node: NodeId,
    pub output: Option<usize>,
    pub frame: Option<i32>,
    pub region: Option<Region>,
    pub revision: u64,
    pub timestamp_unix_ns: u128,
}

pub struct DirtySubscription {
    receiver: mpsc::Receiver<OutputDirty>,
}

impl DirtySubscription {
    pub fn try_recv(&self) -> Result<OutputDirty, mpsc::TryRecvError> { self.receiver.try_recv() }
    pub fn recv_timeout(&self, timeout: std::time::Duration) -> Result<OutputDirty, mpsc::RecvTimeoutError> { self.receiver.recv_timeout(timeout) }
}

#[derive(Default)]
struct DirtyBus {
    listeners: HashMap<(NodeId, Option<usize>), Vec<mpsc::Sender<OutputDirty>>>,
}

impl DirtyBus {
    fn subscribe(&mut self, key: (NodeId, Option<usize>)) -> DirtySubscription {
        let (sender, receiver) = mpsc::channel();
        self.listeners.entry(key).or_default().push(sender);
        DirtySubscription { receiver }
    }

    fn publish(&mut self, event: OutputDirty) {
        let key = (event.node, event.output);
        if let Some(listeners) = self.listeners.get_mut(&key) {
            listeners.retain(|sender| sender.send(event).is_ok());
        }
    }
}

fn overlaps(left: Region, right: Region) -> bool {
    left.x < right.x.saturating_add(right.width) && right.x < left.x.saturating_add(left.width) && left.y < right.y.saturating_add(right.height) && right.y < left.y.saturating_add(left.height)
}

struct WriterProgress {
    frame: i32,
    width: u32,
    height: u32,
    pixels: Vec<Pixel>,
}

impl WriterProgress {
    fn new(frame: i32, width: u32, height: u32) -> Result<Self, String> {
        let count = (width as usize).checked_mul(height as usize).ok_or("Writer preview exceeds the address space")?;
        Ok(Self { frame, width, height, pixels: vec![Pixel::from_straight([0.0, 0.0, 0.0, 1.0]); count] })
    }

    fn update(&mut self, region: Region, raster: &composition_node_api::Raster) -> Result<(), String> {
        let pixels = pixels_for_region(raster, region)?;
        for row in 0..region.height as usize {
            let dest = (region.y as usize + row) * self.width as usize + region.x as usize;
            let start = row * region.width as usize;
            self.pixels[dest..dest + region.width as usize].copy_from_slice(&pixels[start..start + region.width as usize]);
        }
        Ok(())
    }

    fn region(&self, region: Region) -> Result<composition_node_api::Raster, String> {
        region.validate((self.width, self.height))?;
        let mut pixels = Vec::with_capacity(region.width as usize * region.height as usize);
        for y in region.y..region.y + region.height {
            let start = y as usize * self.width as usize + region.x as usize;
            pixels.extend_from_slice(&self.pixels[start..start + region.width as usize]);
        }
        composition_node_api::Raster::new(region, pixels)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionContext {
    Preview,
    Compute,
    DiskExport,
    MemoryExport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvaluationContext {
    pub frame: i32,
}

impl EvaluationContext {
    pub fn at_frame(frame: i32) -> Self {
        Self { frame }
    }
}

fn wait_between_stripes(milliseconds: u64, cancelled: impl Fn() -> bool) -> bool {
    let mut remaining = milliseconds;
    while remaining > 0 {
        if cancelled() {
            return false;
        }
        let step = remaining.min(10);
        std::thread::sleep(std::time::Duration::from_millis(step));
        remaining -= step;
    }
    !cancelled()
}

struct ContainerSource {
    canvas: (u32, u32),
    images: HashMap<NodeId, Vec<Pixel>>,
    external: Option<Arc<dyn ExternalSource>>,
}

impl ExternalSource for ContainerSource {
    fn for_graph(&self, graph: Arc<Graph>) -> Option<Arc<dyn ExternalSource>> { self.external.as_ref().and_then(|source| source.for_graph(graph)) }

    fn describe_raster(&self, node: NodeId) -> Result<Option<RasterFormat>, String> {
        if self.images.contains_key(&node) { return Ok(Some(RasterFormat::rgba32f(Some([self.canvas.0, self.canvas.1])))); }
        match &self.external { Some(source) => source.describe_raster(node), None => Ok(None) }
    }

    fn read(&self, node: NodeId, request: RenderRequest) -> Result<Option<Packet>, String> {
        let Some(image) = self.images.get(&node) else {
            return match &self.external { Some(source) => source.read(node, request), None => Ok(None) };
        };
        request.region.validate(self.canvas)?;
        let mut pixels = Vec::with_capacity(request.region.width as usize * request.region.height as usize);
        for y in request.region.y..request.region.y + request.region.height {
            let index = y as usize * self.canvas.0 as usize + request.region.x as usize;
            pixels.extend_from_slice(&image[index..index + request.region.width as usize]);
        }
        let mut result = Packet::new();
        result.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
        Ok(Some(result))
    }
}

pub struct PacketExecutor {
    context: ExecutionContext,
    prepared: Arc<PreparedGraph>,
    registry: Arc<NodeRegistry>,
    source: Arc<dyn ExternalSource>,
    generation: Arc<AtomicU64>,
    source_generation: Arc<AtomicU64>,
    cache: Arc<Mutex<PacketCache>>,
    subscriptions: Arc<Mutex<DirtyBus>>,
    writer_progress: Arc<Mutex<HashMap<NodeId, WriterProgress>>>,
    dirty_stamps: Arc<Mutex<HashMap<(NodeId, usize), DirtyStamp>>>,
    publication: Arc<Mutex<()>>,
    writer_job: Arc<Mutex<()>>,
    revision: Arc<AtomicU64>,
    flights: Arc<Mutex<HashMap<CacheKey, Weak<Mutex<()>>>>>,
    writer_epoch: Arc<AtomicU64>,
    cms: Arc<cms::Cms>,
    temporal_scopes: Arc<HashMap<NodeId, u64>>,
    diagnostics_enabled: bool,
    node_diagnostics: Arc<Mutex<ScopedStats>>,
    diagnostics_scope: Vec<NodeId>,
}

impl PacketExecutor {
    pub fn new(prepared: Arc<PreparedGraph>, source: Arc<dyn ExternalSource>) -> Result<Self, String> {
        Self::with_context(prepared, source, ExecutionContext::Compute)
    }

    pub fn with_context(prepared: Arc<PreparedGraph>, source: Arc<dyn ExternalSource>, context: ExecutionContext) -> Result<Self, String> {
        Self::with_context_registry(prepared, source, context, Arc::new(NodeRegistry::builtin()))
    }

    pub fn with_registry(prepared: Arc<PreparedGraph>, source: Arc<dyn ExternalSource>, registry: Arc<NodeRegistry>) -> Result<Self, String> {
        Self::with_context_registry(prepared, source, ExecutionContext::Compute, registry)
    }

    pub fn with_context_registry(prepared: Arc<PreparedGraph>, source: Arc<dyn ExternalSource>, context: ExecutionContext, registry: Arc<NodeRegistry>) -> Result<Self, String> {
        prepared.validate()?;
        let temporal_scopes = prepared.graph.nodes().iter().filter(|node| matches!(node.op, NodeOp::Push { .. })).map(|node| (node.id, super::push_pull::scope(&prepared.graph, node.id))).collect();
        Ok(Self { prepared, context, registry, source, generation: Arc::new(AtomicU64::new(1)), source_generation: Arc::new(AtomicU64::new(1)), cache: Arc::new(Mutex::new(PacketCache::new(DEFAULT_CACHE_BYTES, DEFAULT_CACHE_ENTRIES))), subscriptions: Arc::new(Mutex::new(DirtyBus::default())), writer_progress: Arc::new(Mutex::new(HashMap::new())), dirty_stamps: Arc::new(Mutex::new(HashMap::new())), publication: Arc::new(Mutex::new(())), writer_job: Arc::new(Mutex::new(())), revision: Arc::new(AtomicU64::new(1)), flights: Arc::new(Mutex::new(HashMap::new())), writer_epoch: Arc::new(AtomicU64::new(0)), cms: cms::active(), temporal_scopes: Arc::new(temporal_scopes), diagnostics_enabled: std::env::var("COMPOSECRAFT_NODE_DIAGNOSTICS").is_ok_and(|value| value.eq_ignore_ascii_case("ON")), node_diagnostics: Arc::new(Mutex::new(HashMap::new())), diagnostics_scope: Vec::new() })
    }

    fn shared_worker(&self) -> Self {
        Self { context: self.context, prepared: self.prepared.clone(), registry: self.registry.clone(), source: self.source.clone(), generation: self.generation.clone(), source_generation: self.source_generation.clone(), cache: self.cache.clone(), subscriptions: self.subscriptions.clone(), writer_progress: self.writer_progress.clone(), dirty_stamps: self.dirty_stamps.clone(), publication: self.publication.clone(), writer_job: self.writer_job.clone(), revision: self.revision.clone(), flights: self.flights.clone(), writer_epoch: self.writer_epoch.clone(), cms: self.cms.clone(), temporal_scopes: self.temporal_scopes.clone(), diagnostics_enabled: self.diagnostics_enabled, node_diagnostics: self.node_diagnostics.clone(), diagnostics_scope: self.diagnostics_scope.clone() }
    }

    pub fn with_node_diagnostics(mut self, enabled: bool) -> Self {
        self.diagnostics_enabled = enabled;
        self
    }

    pub fn node_diagnostics_enabled(&self) -> bool { self.diagnostics_enabled }

    /// Record a terminal consumer handled by an embedding runtime outside the executor.
    pub fn record_consumer_execution(&self,frame:i32,node:NodeId,elapsed_ns:u128) {
        self.note_execution(frame,node,elapsed_ns);
    }

    pub fn node_diagnostics(&self) -> HashMap<(i32, NodeId), NodeExecutionStats> {
        self.node_diagnostics.lock().unwrap_or_else(|error| error.into_inner()).iter().filter_map(|((frame, scope, node), stats)| (scope == &self.diagnostics_scope).then_some(((*frame, *node), *stats))).collect()
    }

    pub fn clear_node_diagnostics(&self) {
        self.node_diagnostics.lock().unwrap_or_else(|error| error.into_inner()).clear();
    }

    fn note_execution(&self, frame: i32, node: NodeId, elapsed_ns: u128) {
        self.note_scoped_execution(frame, &[], node, elapsed_ns);
    }

    fn note_scoped_execution(&self, frame: i32, scope: &[NodeId], node: NodeId, elapsed_ns: u128) {
        if !self.diagnostics_enabled { return; }
        let mut path = self.diagnostics_scope.clone();
        path.extend_from_slice(scope);
        let key = (frame, path, node);
        let mut store = self.node_diagnostics.lock().unwrap_or_else(|error| error.into_inner());
        let entry = store.entry(key.clone()).or_default();
        entry.executions += 1;
        entry.inclusive_ns = entry.inclusive_ns.saturating_add(elapsed_ns);
        if std::env::var("COMPOSECRAFT_NODE_DIAGNOSTICS").is_ok_and(|value| value.eq_ignore_ascii_case("ON")) {
            let mut global = GLOBAL_DIAGNOSTICS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|error| error.into_inner());
            let entry = global.entry(key).or_default();
            entry.executions += 1;
            entry.inclusive_ns = entry.inclusive_ns.saturating_add(elapsed_ns);
            if global.len() > 4096 { global.retain(|(observed_frame, _, _), _| *observed_frame >= frame.saturating_sub(4)); }
        }
    }

    fn note_cache_hit(&self, frame: i32, node: NodeId) {
        if !self.diagnostics_enabled { return; }
        let key = (frame, self.diagnostics_scope.clone(), node);
        let mut store = self.node_diagnostics.lock().unwrap_or_else(|error| error.into_inner());
        store.entry(key.clone()).or_default().cache_hits += 1;
        if std::env::var("COMPOSECRAFT_NODE_DIAGNOSTICS").is_ok_and(|value| value.eq_ignore_ascii_case("ON")) {
            GLOBAL_DIAGNOSTICS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|error| error.into_inner()).entry(key).or_default().cache_hits += 1;
        }
    }

    fn resolved_render_op(&self,graph:&Graph,node:NodeId,frame:i32,context:&ContextNode,scope:&[NodeId])->Result<NodeOp,String> {
        if !self.diagnostics_enabled { return graph.resolved_operation(node,frame,context); }
        let (op,timings)=graph.resolved_operation_profiled(node,frame,context)?;
        for (id,ns) in timings { self.note_scoped_execution(frame,scope,id,ns); }
        Ok(op)
    }

    fn temporal_scope(&self, node: NodeId) -> u64 {
        self.temporal_scopes.get(&node).copied().unwrap_or_else(|| super::push_pull::scope(&self.prepared.graph, node))
    }

    pub fn context(&self) -> ExecutionContext {
        self.context
    }

    pub fn context_node_at(&self, render_frame: i32) -> Result<ContextNode, String> {
        self.prepared.context_node_at(render_frame)
    }

    pub fn with_cache_limits(mut self, bytes: usize, entries: usize) -> Self {
        self.cache = Arc::new(Mutex::new(PacketCache::new(bytes, entries)));
        self
    }

    pub fn invalidate(&self) {
        let _publication = self.publication.lock().unwrap_or_else(|e| e.into_inner());
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.source_generation.fetch_add(1, Ordering::AcqRel);
        self.registry.invalidate();
        self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
        self.writer_progress.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
        self.dirty_stamps.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
    }

    /// A subscriber receives a notification only for the selected output.
    pub fn subscribe_output(&self, node: NodeId, output: usize) -> Result<DirtySubscription, String> {
        let instance = self.prepared.graph.node(node).ok_or_else(|| format!("missing node {node}"))?;
        if output >= instance.outputs.len() { return Err(format!("node {node} has no output {output}")); }
        Ok(self.subscriptions.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).subscribe((node, Some(output))))
    }

    /// Viewer is a sink, so its subscription is to input changes rather than an output.
    pub fn subscribe_viewer(&self, node: NodeId) -> Result<DirtySubscription, String> {
        let instance = self.prepared.graph.node(node).ok_or_else(|| format!("missing node {node}"))?;
        if !matches!(instance.op, NodeOp::Viewer) { return Err(format!("node {node} is not a Viewer")); }
        Ok(self.subscriptions.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).subscribe((node, None)))
    }

    /// A source or kernel emits one event. Connected downstream nodes are notified
    /// through the graph, and their cached packets are invalidated. Unchanged branches
    /// retain their cache entries. Downstream invalidation is conservative: until a
    /// kernel supplies an ROI dependency map, any upstream pixel may affect any ROI.
    pub fn mark_output_dirty(&self, node: NodeId, output: usize, frame: Option<i32>, region: Option<Region>) -> Result<u64, String> {
        let _publication = self.publication.lock().unwrap_or_else(|e| e.into_inner());
        self.mark_dirty_locked(node, output, frame, region, false)
    }

    fn mark_dirty_locked(&self, node: NodeId, output: usize, frame: Option<i32>, region: Option<Region>, writer: bool) -> Result<u64, String> {
        let instance = self.prepared.graph.node(node).ok_or_else(|| format!("missing node {node}"))?;
        if output >= instance.outputs.len() { return Err(format!("node {node} has no output {output}")); }
        if let Some(region) = region { region.validate((self.prepared.render.width, self.prepared.render.height))?; }
        if !writer { self.generation.fetch_add(1, Ordering::AcqRel); } else { self.writer_epoch.fetch_add(1, Ordering::AcqRel); }
        let revision = self.revision.fetch_add(1, Ordering::AcqRel) + 1;
        let stamp = DirtyStamp::now(revision);
        let mut pending = VecDeque::from([(node, Some(output), region)]);
        let mut visited = HashSet::new();
        let mut notifications = Vec::new();
        let mut cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut stamps = self.dirty_stamps.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        while let Some((current, port, scope)) = pending.pop_front() {
            if !visited.insert((current, port)) { continue; }
            let mut scope = scope;
            if !writer {
                let mut progress = self.writer_progress.lock().unwrap_or_else(|e| e.into_inner());
                if progress.get(&current).is_some_and(|state| frame.is_none_or(|f| f == state.frame)) {
                    progress.remove(&current);
                    scope = None;
                }
            }
            if self.prepared.graph.node(current).is_some_and(|entry| matches!(&entry.op, NodeOp::ParticleEmit { .. } | NodeOp::ParticleSimulate { .. } | NodeOp::ParticleModify { .. })) { scope = None; }
            cache.invalidate_node(current, port, frame, scope);
            if let Some(index) = port { stamps.insert((current, index), stamp); }
            notifications.push(OutputDirty { node: current, output: port, frame, region: scope, revision, timestamp_unix_ns: stamp.timestamp_unix_ns });
            for downstream in self.prepared.graph.nodes() {
                let connected = downstream.inputs.iter().enumerate().any(|(slot, input)| *input == Some(current) && downstream.input_outputs.get(slot).copied().unwrap_or(0) == port.unwrap_or(usize::MAX));
                if !connected { continue; }
                if matches!(downstream.op, NodeOp::Viewer) {
                    pending.push_back((downstream.id, None, None));
                } else {
                    for index in 0..downstream.outputs.len() { pending.push_back((downstream.id, Some(index), None)); }
                }
            }
        }
        drop(stamps);
        drop(cache);
        if notifications.iter().any(|event| self.prepared.graph.node(event.node).is_some_and(|node| matches!(node.op, NodeOp::Ofx { .. }))) {
            self.source_generation.fetch_add(1, Ordering::AcqRel);
            self.registry.invalidate();
        }
        let mut bus = self.subscriptions.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for event in notifications { bus.publish(event); }
        Ok(revision)
    }

    /// Latest dirty timestamp for a specific output, including events whose
    /// raster ROI has not yet been requested. No output is created for Viewer.
    pub fn dirty_stamp(&self, node: NodeId, output: usize) -> Option<DirtyStamp> {
        self.dirty_stamps.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(&(node, output)).copied()
    }

    fn ensure_dirty_stamp(&self, node: NodeId, output: usize) -> DirtyStamp {
        let revision = self.revision.load(Ordering::Acquire);
        *self.dirty_stamps.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).entry((node, output)).or_insert_with(|| DirtyStamp::now(revision))
    }

    pub fn cache_stats(&self) -> CacheStats {
        self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).stats()
    }

    fn evaluate_container(&self, instance: &Node, output: usize, request: RenderRequest, generation: u64) -> Result<Arc<Packet>, String> {
        let NodeOp::Container { content, .. } = &instance.op else { unreachable!() };
        let inner = Graph::from_container_content(content).map_err(|error| error.to_string())?;
        let endpoint = inner.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerOutput { index } if index == output)).ok_or_else(|| format!("Container {} missing internal Output {}", instance.id, output + 1))?.id;
        let mut images = HashMap::new();
        let canvas_region = Region { x: 0, y: 0, width: request.canvas.0, height: request.canvas.1 };
        for node in inner.nodes() {
            let NodeOp::ContainerInput { index } = &node.op else { continue; };
            let pixels = if let Some(upstream) = instance.inputs.get(*index).copied().flatten() {
                let source_output = instance.input_outputs.get(*index).copied().unwrap_or(0);
                let upstream_packet = self.image_packet(upstream, source_output, RenderRequest { region: canvas_region, ..request }, generation)?;
                let raster = upstream_packet.raster(RASTER_CHANNEL).or_else(|_| upstream_packet.raster("RGBA"))?;
                pixels_for_region(raster, canvas_region)?
            } else {
                vec![Pixel::from_straight([0.0, 0.0, 0.0, 0.0]); request.canvas.0 as usize * request.canvas.1 as usize]
            };
            images.insert(node.id, pixels);
        }
        let mut render = RenderSettings::for_output(endpoint, request.canvas.0, request.canvas.1);
        render.frame = request.frame;
        render.first_frame = request.frame;
        render.last_frame = request.frame;
        let context = self.context_node_at(request.frame)?;
        let nested_graph = Arc::new(inner);
        let external = self.source.for_graph(Arc::new(nested_graph.resolved_reader_snapshot(request.frame, &context)?));
        let prepared = Arc::new(PreparedGraph::new((*nested_graph).clone(), render)?.with_context_node(context));
        let source = Arc::new(ContainerSource { canvas: request.canvas, images, external });
        let mut executor = PacketExecutor::with_context_registry(prepared, source, self.context, Arc::new(self.registry.fresh_scope()))?;
        executor.diagnostics_enabled = self.diagnostics_enabled;
        executor.node_diagnostics = self.node_diagnostics.clone();
        executor.diagnostics_scope = self.diagnostics_scope.clone();
        executor.diagnostics_scope.push(instance.id);
        executor.request_frame(endpoint, 0, request.frame, request.region)
    }

    fn geometry_description(&self, node: NodeId) -> Result<Option<OutputDescription>, String> {
        let base = self.prepared.graph.node(node).ok_or_else(|| format!("missing node {node}"))?;
        if base.disabled || !matches!(&base.op, NodeOp::PolyCurve { .. } | NodeOp::SdfMeta { .. }) { return Ok(None); }
        let mut n = base.clone();
        n.op = self.prepared.graph.resolved_operation(base.id, self.prepared.render.frame, &self.context_node_at(self.prepared.render.frame)?)?;
        let kernel = self.registry.get(&n.op).ok_or("missing geometry kernel")?;
        let mut description = kernel.output_descriptions(&n).into_iter().nth(1).ok_or("missing geometry output")?;
        if matches!(&n.op, NodeOp::PolyCurve { curve_source: composition_core::CurveSource::Input, .. }) {
            if let Some(source) = n.inputs.first().copied().flatten() {
                let index = n.input_outputs.first().copied().unwrap_or(0);
                let upstream = if index <= 1 { self.geometry_description(source)? } else { None };
                let upstream = match upstream { Some(d) => Some(d), None => self.output_descriptions(source)?.into_iter().nth(index) };
                if let Some(upstream) = upstream { for channel in upstream.channels { if channel.contract == ChannelContract::Spline && !description.channels.iter().any(|c| c.name == channel.name) { description.channels.push(channel); } } }
            }
        }
        description.channels.push(ChannelDescription { name: DIRTY_CHANNEL.into(), contract: ChannelContract::Dirty });
        Ok(Some(description))
    }

    pub fn output_descriptions(&self, node: NodeId) -> Result<Vec<OutputDescription>, String> {
        let base = self.prepared.graph.node(node).ok_or_else(|| format!("missing node {node}"))?;
        if matches!(base.op, NodeOp::AnimCurve { .. }) { return Ok(Vec::new()); }
        let mut evaluated = base.clone();
        evaluated.op = self.prepared.graph.resolved_operation(base.id, self.prepared.render.frame, &self.context_node_at(self.prepared.render.frame)?)?;
        let instance = &evaluated;
        let kernel = self.registry.get(&instance.op).ok_or_else(|| format!("node {} has no registered kernel", instance.id))?;
        let mut descriptions = kernel.output_descriptions(instance);
        if let NodeOp::Push { fallback_frame, .. } = &instance.op {
            let no_visible_source = instance.inputs.iter().all(Option::is_none) || (*fallback_frame == Some(self.prepared.render.frame) && instance.inputs.get(1).copied().flatten().is_none());
            if no_visible_source {
                if let Some(output) = descriptions.first_mut() { output.channels.clear(); }
            } else if let Some((slot, upstream)) = instance.inputs.iter().enumerate().find_map(|(slot, id)| id.map(|value| (slot, value))) {
                let port = instance.input_outputs.get(slot).copied().unwrap_or(0);
                if let Some(inherited) = self.output_descriptions(upstream)?.get(port) {
                    if let Some(output) = descriptions.first_mut() {
                        output.channels = inherited.channels.clone();
                    }
                }
            }
            if let Some(output) = descriptions.first_mut() {
                for channel in &mut output.channels {
                    if let ChannelContract::Raster(format) = &mut channel.contract {
                        if format.dimensions.is_none() { format.dimensions = Some([self.prepared.render.width, self.prepared.render.height]); }
                    }
                }
            }
        } else if matches!(&instance.op, NodeOp::Pull { .. }) {
            if let Some(output) = descriptions.first_mut() {
                output.channels.push(ChannelDescription { name: composition_node_api::PARTICLES_CHANNEL.into(), contract: ChannelContract::Particles });
                for channel in &mut output.channels {
                    if let ChannelContract::Raster(format) = &mut channel.contract {
                        format.dimensions = Some([self.prepared.render.width, self.prepared.render.height]);
                    }
                }
            }
        }
        if matches!(&instance.op, NodeOp::Solid { .. }) {
            for description in &mut descriptions {
                for channel in &mut description.channels {
                    if channel.name == RASTER_CHANNEL {
                        if let ChannelContract::Raster(format) = &mut channel.contract {
                            format.dimensions = Some([self.prepared.render.width, self.prepared.render.height]);
                            format.validate()?;
                        }
                    }
                }
            }
        } else if matches!(&instance.op, NodeOp::Read { .. } | NodeOp::ImageInput | NodeOp::ExternalSource { .. } | NodeOp::ContainerInput { .. }) {
            if let Some(format) = self.source.describe_raster(node)? {
                format.validate()?;
                for description in &mut descriptions {
                    for channel in &mut description.channels {
                        if channel.name == RASTER_CHANNEL {
                            channel.contract = ChannelContract::Raster(format.clone());
                        }
                    }
                }
            }
            if !matches!(instance.op, NodeOp::ExternalSource { .. }) && self.source.describe_native_curves(node)? {
                for description in &mut descriptions {
                    if !description.channels.iter().any(|channel| channel.name == NATIVE_CURVES_CHANNEL) {
                        description.channels.push(ChannelDescription { name: NATIVE_CURVES_CHANNEL.into(), contract: ChannelContract::NativeCurves });
                    }
                }
            }
        } else if matches!(&instance.op, NodeOp::Background { .. } | NodeOp::Checkerboard { .. } | NodeOp::Shape { .. } | NodeOp::Ramp { .. } | NodeOp::PolyCurve { .. } | NodeOp::CurveRegion { .. }) {
            let mut has_raster_input = false;
            if let Some(source) = instance.inputs.first().and_then(|value| *value) {
                let index = instance.input_outputs.first().copied().unwrap_or(0);
                let geometry = if index == 1 { self.geometry_description(source)? } else { None };
                let source = match geometry { Some(description) => Some(description), None => self.output_descriptions(source)?.into_iter().nth(index) };
                if let (Some(description), Some(source)) = (descriptions.first_mut(), source.as_ref()) {
                    has_raster_input = source.channels.iter().any(|channel| channel.name == RASTER_CHANNEL && matches!(&channel.contract, ChannelContract::Raster(_)));
                    if let Some(source_format) = source.channels.iter().find_map(|channel| match &channel.contract {
                        ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format.clone()),
                        _ => None,
                    }) {
                        for channel in &mut description.channels {
                            if channel.name == RASTER_CHANNEL { channel.contract = ChannelContract::Raster(source_format.clone()); }
                        }
                    }
                    let polycurve = matches!(&instance.op, NodeOp::PolyCurve { .. });
                    let input_curve = matches!(&instance.op, NodeOp::PolyCurve { curve_source: composition_core::CurveSource::Input, .. });
                    let apply = instance.op.generator_options().is_some_and(|options| options.apply);
                    for channel in &source.channels {
                        let spline = matches!(channel.name.as_str(), "spline.width" | "spline.offset" | "spline.opacity");
                        let inherit = !matches!(&instance.op, NodeOp::CurveRegion { .. }) && (polycurve || apply || (input_curve && spline));
                        if inherit && channel.name != DIRTY_CHANNEL && !description.channels.iter().any(|existing| existing.name == channel.name) { description.channels.push(channel.clone()); }
                    }
                    if input_curve { if let Some(aux) = descriptions.get_mut(1) { for channel in &source.channels { if channel.contract == ChannelContract::Spline && !aux.channels.iter().any(|existing| existing.name == channel.name) { aux.channels.push(channel.clone()); } } } }
                }
            }
            if matches!(&instance.op, NodeOp::PolyCurve { .. }) && !has_raster_input {
                if let Some(primary) = descriptions.first_mut() {
                    primary.channels.retain(|channel| channel.name != RASTER_CHANNEL && channel.name != composition_node_api::RASTER_INFO_CHANNEL);
                }
            }
        } else if matches!(&instance.op, NodeOp::Point { .. } | NodeOp::ParticleModify { .. }) {
            if let Some(source) = instance.inputs.first().and_then(|value| *value) {
                let port = instance.input_outputs.first().copied().unwrap_or(0);
                let upstream = self.output_descriptions(source)?;
                if let (Some(primary), Some(inherited)) = (descriptions.first_mut(), upstream.get(port)) {
                    for channel in &inherited.channels {
                        if !primary.channels.iter().any(|existing| existing.name == channel.name) {
                            primary.channels.push(channel.clone());
                        }
                    }
                }
            }
        } else if let NodeOp::Fit { width, height, .. } = &instance.op {
            if let Some(source) = instance.inputs.first().and_then(|value| *value) {
                let upstream_output = instance.input_outputs.first().copied().unwrap_or(0);
                let upstream = self.output_descriptions(source)?;
                if let (Some(downstream), Some(upstream)) = (descriptions.first_mut(), upstream.get(upstream_output)) {
                    downstream.channels = upstream.channels.clone();
                }
                let target = instance.inputs.get(1).and_then(|value| *value).and_then(|source| {
                    let upstream_output = instance.input_outputs.get(1).copied().unwrap_or(0);
                    self.output_descriptions(source).ok().and_then(|outputs| outputs.get(upstream_output).cloned()).and_then(|description| {
                        description.channels.into_iter().find_map(|channel| match channel.contract {
                            ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => format.dimensions,
                            _ => None,
                        })
                    })
                }).unwrap_or([*width, *height]);
                if let Some(description) = descriptions.first_mut() {
                    for channel in &mut description.channels {
                        if channel.name == RASTER_CHANNEL {
                            if let ChannelContract::Raster(format) = &mut channel.contract {
                                format.dimensions = Some(target);
                                format.validate()?;
                            }
                        }
                    }
                }
            }
        } else if matches!(&instance.op, NodeOp::ChannelMath { .. } | NodeOp::RasterMix { .. } | NodeOp::ChannelShuffle { .. } | NodeOp::AlphaMult { .. } | NodeOp::Flip { .. } | NodeOp::Symmetry { .. } | NodeOp::Line { .. }) {
            let selected = if instance.inputs.first().copied().flatten().is_some() { 0 } else { 1 };
            let source = instance.inputs.get(selected).copied().flatten().ok_or_else(|| format!("Raster FX {} has no required raster input", instance.id))?;
            let index = instance.input_outputs.get(selected).copied().unwrap_or(0);
            let upstream = self.output_descriptions(source)?;
            let inherited = upstream.get(index).ok_or_else(|| format!("Raster FX {} source has no output {index}", instance.id))?;
            let mut format = inherited.channels.iter().find_map(|channel| match &channel.contract {
                ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format.clone()),
                _ => None,
            }).ok_or_else(|| format!("Raster FX {} source has no raster format", instance.id))?;
            if let NodeOp::ChannelShuffle { shuffle } = &instance.op {
                if shuffle.len() == 1 { format.components = vec![shuffle.clone()]; format.alpha_mode = composition_core::AlphaMode::None; }
            }
            if let NodeOp::AlphaMult { mode } = &instance.op {
                format.alpha_mode = if *mode == composition_core::AlphaMultiplyMode::Unpremultiply { composition_core::AlphaMode::Straight } else { composition_core::AlphaMode::Premultiplied };
            }
            if format.dimensions.is_none() { return Err(format!("Raster FX {} source has no raster dimensions", instance.id)); }
            format.validate()?;
            let mut description = raster_output(instance.outputs.first().map_or("raster", |port| port.name.as_str()), format);
            description.channels.extend(inherited.channels.iter().filter(|item| matches!(item.contract, ChannelContract::Point | ChannelContract::PointRgba | ChannelContract::Matrix)).cloned());
            descriptions = vec![description];
        } else if matches!(&instance.op, NodeOp::Merge { .. } | NodeOp::Over) {
            let transient = matches!(&instance.op, NodeOp::Merge { operation: composition_core::MergeOperation::Transient, .. });
            let selected = match &instance.op { NodeOp::Merge { format_source, swap, .. } if !transient => format_source.input_index() ^ (*swap as usize), NodeOp::Merge { .. } => 0, _ => MergeFormatSource::B.input_index() };
            let source = instance.inputs.get(selected).copied().flatten().ok_or_else(|| format!("Merge {} has no connected format source input {}", instance.id, selected + 1))?;
            let index = instance.input_outputs.get(selected).copied().unwrap_or(0);
            let upstream = self.output_descriptions(source)?;
            let inherited = upstream.get(index).ok_or_else(|| format!("Merge {} selected input has no output {index}", instance.id))?;
            if transient {
                descriptions = vec![OutputDescription { name: instance.outputs.first().map_or("output", |port| port.name.as_str()).to_owned(), channels: inherited.channels.clone() }];
            } else {
            let format = inherited.channels.iter().find_map(|channel| match &channel.contract {
                ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format.clone()),
                _ => None,
            }).ok_or_else(|| format!("Merge {} selected input has no raster format", instance.id))?;
            if format.dimensions.is_none() { return Err(format!("Merge {} selected input has no raster dimensions", instance.id)); }
            format.validate()?;
            descriptions = vec![raster_output(instance.outputs.first().map_or("raster", |port| port.name.as_str()), format)];
            if let Some(description) = descriptions.first_mut() {
                for channel in &inherited.channels {
                    if channel.name != RASTER_CHANNEL && channel.name != composition_node_api::RASTER_INFO_CHANNEL && channel.name != DIRTY_CHANNEL {
                        description.channels.push(channel.clone());
                    }
                }
            }
            }
        } else if matches!(&instance.op, NodeOp::Ofx { .. }) {
            let mut inputs = Vec::with_capacity(instance.inputs.len());
            for (slot, upstream) in instance.inputs.iter().enumerate() {
                let format = if let Some(source) = upstream {
                    let output = instance.input_outputs.get(slot).copied().unwrap_or(0);
                    self.output_descriptions(*source)?.get(output).and_then(|description| description.channels.iter().find_map(|channel| match &channel.contract {
                        ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format.clone()),
                        _ => None,
                    }))
                } else { None };
                inputs.push(format);
            }
            let format = kernel.output_raster_format(instance, &inputs, [self.prepared.render.width, self.prepared.render.height], self.prepared.render.frame)?.ok_or_else(|| format!("OFX node {} does not declare a raster format", instance.id))?;
            format.validate()?;
            descriptions = instance.outputs.iter().map(|port| raster_output(&port.name, format.clone())).collect();
        } else if matches!(&instance.op, NodeOp::Container { .. }) {
            descriptions = instance.outputs.iter().map(|port| raster_output(&port.name, RasterFormat::rgba32f(Some([self.prepared.render.width, self.prepared.render.height])))).collect();
        } else if matches!(&instance.op, NodeOp::Write { .. } | NodeOp::Output | NodeOp::ContainerOutput { .. } | NodeOp::Placeholder { .. } | NodeOp::Displace { .. } | NodeOp::Exposure { .. } | NodeOp::Invert | NodeOp::Pan { .. } | NodeOp::Transform { .. } | NodeOp::FourPoints { .. } | NodeOp::Blur { .. } | NodeOp::Crop { .. } | NodeOp::Grade { .. } | NodeOp::ColorCorrect { .. }) {
            let mut upstream_raster = None;
            if let Some(source) = instance.inputs.first().and_then(|value| *value) {
                let upstream_output = instance.input_outputs.first().copied().unwrap_or(0);
                let upstream = self.output_descriptions(source)?;
                if let (Some(downstream), Some(upstream)) = (descriptions.first_mut(), upstream.get(upstream_output)) {
                    downstream.channels = upstream.channels.clone();
                }
                upstream_raster = upstream.get(upstream_output).and_then(|out| out.channels.iter().find_map(|channel| {
                    match &channel.contract {
                        ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format.clone()),
                        _ => None,
                    }
                }));
            }
            if let NodeOp::Write { format, force_resolution, .. } = &instance.op {
                let mut desired = if *force_resolution {
                    format.clone().or(upstream_raster).unwrap_or_else(|| RasterFormat::rgba32f(None))
                } else {
                    upstream_raster.ok_or_else(|| format!("Writer {} cannot determine dimensions from input raster info", instance.id))?
                };
                if desired.dimensions.is_none() {
                    if *force_resolution {
                        desired.dimensions = Some([self.prepared.render.width, self.prepared.render.height]);
                    } else {
                        return Err(format!("Writer {} requires input raster info with dimensions when Force resolution is disabled", instance.id));
                    }
                }
                desired.validate()?;
                descriptions = vec![raster_output(instance.outputs.first().map_or("raster", |port| port.name.as_str()), desired)];
            }
        }
        // Each output carries a reserved event timestamp channel independently
        // of which raster or user-defined channels the node produces.
        for description in &mut descriptions {
            description.channels.retain(|channel| channel.name != DIRTY_CHANNEL);
            description.channels.push(ChannelDescription { name: DIRTY_CHANNEL.into(), contract: ChannelContract::Dirty });
        }
        Ok(descriptions)
    }

    pub fn request(&self, node: NodeId, output: usize, region: Region) -> Result<Arc<Packet>, String> {
        self.request_frame(node, output, self.prepared.render.frame, region)
    }

    pub fn request_data_frame(&self, node: NodeId, output: usize, frame: i32) -> Result<Arc<Packet>, String> {
        let project = [self.prepared.render.width, self.prepared.render.height];
        let direct_geometry = self.prepared.graph.node(node).is_some_and(|n| !n.disabled && (output == 1 && matches!(&n.op, NodeOp::PolyCurve { .. } | NodeOp::SdfMeta { .. }) || (output == 2 && matches!(&n.op, NodeOp::ExternalSource { .. })) || matches!(&n.op, NodeOp::CurveSelect { .. })));
        let [width, height] = if direct_geometry { project } else { self.native_raster_size(node, output).unwrap_or(project) };
        self.evaluate(node, output, RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, frame, canvas: (width, height) }, self.generation.load(Ordering::Acquire))
    }

    pub fn native_raster_size(&self, node: NodeId, output: usize) -> Result<[u32; 2], String> {
        let descriptions = self.output_descriptions(node)?;
        let description = descriptions.get(output).ok_or_else(|| format!("node {node} has no output {output}"))?;
        description.channels.iter().find_map(|channel| match &channel.contract {
            ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format.dimensions.unwrap_or([self.prepared.render.width, self.prepared.render.height])),
            _ => None,
        }).ok_or_else(|| format!("node {node} output {output} has no raster channel"))
    }

    pub fn request_native_frame(&self, node: NodeId, output: usize, frame: i32, region: Region) -> Result<Arc<Packet>, String> {
        let [width, height] = self.native_raster_size(node, output)?;
        let request = RenderRequest { region, frame, canvas: (width, height) };
        self.evaluate(node, output, request, self.generation.load(Ordering::Acquire))
    }

    pub fn request_frame(&self, node: NodeId, output: usize, frame: i32, region: Region) -> Result<Arc<Packet>, String> {
        self.request_with_context(node, output, EvaluationContext::at_frame(frame), region)
    }

    pub fn request_with_context(&self, node: NodeId, output: usize, context: EvaluationContext, region: Region) -> Result<Arc<Packet>, String> {
        let render = &self.prepared.render;
        let request = RenderRequest { region, frame: context.frame, canvas: (render.width, render.height) };
        self.validate_request(request)?;
        let generation = self.generation.load(Ordering::Acquire);
        if self.prepared.graph.node(node).is_some_and(|n| matches!(n.op,NodeOp::Output | NodeOp::ContainerOutput { .. })) { self.image_packet(node,output,request,generation) }
        else { self.evaluate(node, output, request, generation) }
    }

    fn image_packet(&self, node: NodeId, output: usize, request: RenderRequest, generation: u64) -> Result<Arc<Packet>, String> {
        if let Some(packet) = self.deferred_packet(node, output, request, generation, None)? { return Ok(packet); }
        self.materialize_pending(node, output, request, generation)
    }

    fn boundary_packet(&self, node: NodeId, output: usize, request: RenderRequest, generation: u64, preserve_data: bool) -> Result<Arc<Packet>, String> {
        let Some(image) = self.deferred_packet(node,output,request,generation,None)? else { return self.materialize_pending(node,output,request,generation); };
        if !preserve_data { return Ok(image); }
        let auxiliary = self.output_descriptions(node)?.get(output).is_some_and(|d| d.channels.iter().any(|c| !matches!(c.contract,ChannelContract::Raster(_) | ChannelContract::RasterInfo | ChannelContract::Dirty) && c.name != composition_node_api::SIZE_CHANNEL));
        if !auxiliary { return Ok(image); }
        let raw = self.evaluate(node,output,RenderRequest { region:Region{x:0,y:0,width:1,height:1},..request },generation)?;
        let mut packet = (*image).clone();
        for (name, channel) in raw.channels() {
            if !matches!(channel,Channel::Raster(_) | Channel::RasterInfo(_) | Channel::Dirty(_)) && packet.channel(name).is_none() { packet.copy_channel_from(name,&raw,name)?; }
        }
        Ok(Arc::new(packet))
    }

    fn viewer_input(&self, node: NodeId, frame: i32, region: Region) -> Result<Arc<Packet>, String> {
        self.viewer_input_at(node, frame, region, self.generation.load(Ordering::Acquire))
    }

    fn viewer_input_at(&self, node: NodeId, frame: i32, region: Region, generation: u64) -> Result<Arc<Packet>, String> {
        let instance = self.prepared.graph.node(node).ok_or_else(|| format!("missing Viewer node {node}"))?;
        if !matches!(instance.op, NodeOp::Viewer) {
            return Err(format!("node {node} is not a Viewer"));
        }
        let request = RenderRequest { region, frame, canvas: (self.prepared.render.width, self.prepared.render.height) };
        self.validate_request(request)?;
        let _timer = self.diagnostics_enabled.then(|| NodeTimer { executor: self, node, frame, start: Instant::now() });
        let source = instance.inputs.first().copied().flatten().ok_or_else(||format!("Viewer {node} has no input"))?;
        let port = instance.input_outputs.first().copied().unwrap_or(0);
        let packet = self.image_packet(source,port,request,generation)?;
        let raster = packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))?;
        if raster.region.x > region.x || raster.region.y > region.y || raster.region.x.saturating_add(raster.region.width) < region.x.saturating_add(region.width) || raster.region.y.saturating_add(raster.region.height) < region.y.saturating_add(region.height) {
            return Err(format!("Viewer {node} input raster does not cover requested ROI"));
        }
        if self.generation.load(Ordering::Acquire) != generation {
            return Err("render invalidated while presenting Viewer".into());
        }
        Ok(packet)
    }

    pub fn view_region_frame(&self, node: NodeId, frame: i32, region: Region, sink: &dyn ViewerSink) -> Result<(), String> {
        self.view_region_with_context(node, EvaluationContext::at_frame(frame), region, sink)
    }

    pub fn view_region_with_context(&self, node: NodeId, context: EvaluationContext, region: Region, sink: &dyn ViewerSink) -> Result<(), String> {
        let packet = self.viewer_input(node, context.frame, region)?;
        let raster = packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))?;
        sink.present(node, RenderRequest { region, frame: context.frame, canvas: (self.prepared.render.width, self.prepared.render.height) }, raster)
    }

    pub fn view_region(&self, node: NodeId, region: Region, sink: &dyn ViewerSink) -> Result<(), String> {
        self.view_region_frame(node, self.prepared.render.frame, region, sink)
    }

    pub fn view_pixels_frame_with_info(&self, node: NodeId, frame: i32, region: Region) -> Result<(Vec<Pixel>, Option<[u32; 4]>), String> {
        let packet = self.viewer_input(node, frame, region)?;
        let crop = packet.raster_info().and_then(|info| info.crop_bounds);
        let raster = packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))?;
        Ok((pixels_for_region(raster, region)?, crop))
    }

    pub fn view_pixels_frame(&self, node: NodeId, frame: i32, region: Region) -> Result<Vec<Pixel>, String> {
        self.view_pixels_frame_with_info(node, frame, region).map(|(pixels, _)| pixels)
    }

    fn writer_source_region(&self, node: NodeId, request: RenderRequest, generation: u64) -> Result<Packet, String> {
        let _timer = self.diagnostics_enabled.then(|| NodeTimer { executor: self, node, frame: request.frame, start: Instant::now() });
        let instance = self.prepared.graph.node(node).ok_or_else(|| format!("missing Writer node {node}"))?;
        let evaluated = self.resolved_render_op(&self.prepared.graph,node,request.frame,&self.context_node_at(request.frame)?,&[])?;
        let NodeOp::Write { border, interpolation, .. } = &evaluated else {
            return Err(format!("node {node} is not a Writer"));
        };
        if *border == composition_core::FitBorderMode::Color {
            if let Some(source) = instance.inputs.first().copied().flatten() {
                let port=instance.input_outputs.first().copied().unwrap_or(0);
                if let Some(rendered)=self.deferred_packet(source,port,request,generation,Some(*interpolation))? {
                    let mut packet=(*rendered).clone();
                    let format=self.output_descriptions(node)?.into_iter().next().and_then(|d|d.channels.into_iter().find_map(|c|match c.contract {ChannelContract::Raster(f) if c.name==RASTER_CHANNEL=>Some(f),_=>None})).unwrap_or_else(||RasterFormat::rgba32f(Some([request.canvas.0,request.canvas.1])));
                    let crop=packet.raster_info().and_then(|info|info.crop_bounds);
                    let mut info=RasterInfo::new(format,[request.canvas.0,request.canvas.1])?;
                    info.crop_bounds=crop;
                    packet.set_raster_info(info)?;
                    return Ok(packet);
                }
            }
        }
        let mut adapter = instance.clone();
        adapter.op = NodeOp::Fit {
            mode: FitMode::Fill,
            align: FitAlign::Center,
            border: *border,
            interpolation: *interpolation,
            bgcolor: [0.0, 0.0, 0.0, 0.0],
            width: request.canvas.0,
            height: request.canvas.1,
        };
        let resolver = InputResolver { executor: self, node, generation, source_generation: self.source_generation.load(Ordering::Acquire), requested: request, observed: Mutex::new(BTreeMap::new()) };
        let mut packet = BasicKernel.evaluate(&adapter, 0, request, &resolver)?;
        let info = self.output_descriptions(node)?.into_iter().next().and_then(|description| description.channels.into_iter().find_map(|channel| match channel.contract {
            ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format),
            _ => None,
        })).unwrap_or_else(|| RasterFormat::rgba32f(Some([request.canvas.0, request.canvas.1])));
        let crop = resolver.input(0, request)?.raster_info().and_then(|metadata| metadata.crop_bounds);
        let mut metadata = RasterInfo::new(info, [request.canvas.0, request.canvas.1])?;
        metadata.crop_bounds = crop.map(|[left, top, right, bottom]| [left.min(request.canvas.0), top.min(request.canvas.1), right.min(request.canvas.0), bottom.min(request.canvas.1)]).filter(|bounds| bounds[0] < bounds[2] && bounds[1] < bounds[3]);
        packet.set_raster_info(metadata)?;
        Ok(packet)
    }

    fn writer_eligible(&self, node: NodeId, frame: i32) -> Result<bool, String> {
        let evaluated = self.prepared.graph.resolved_operation(node, frame, &self.context_node_at(frame)?)?;
        let NodeOp::Write { first_frame, last_frame, frame_increment, .. } = &evaluated else { return Err(format!("node {node} is not a Write node")); };
        Ok(*frame_increment > 0 && frame >= *first_frame && frame <= *last_frame && (i64::from(frame) - i64::from(*first_frame)) % i64::from(*frame_increment) == 0)
    }

    fn commit_writer(&self, node: NodeId, request: RenderRequest, generation: u64, packet: &Packet, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        let raster = packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))?;
        let _publication = self.publication.lock().unwrap_or_else(|e| e.into_inner());
        if cancelled() || self.generation.load(Ordering::Acquire) != generation { return Err("render cancelled".into()); }
        let previous_frame = self.writer_progress.lock().unwrap_or_else(|e| e.into_inner()).get(&node).map(|state| state.frame);
        if let Some(previous) = previous_frame.filter(|previous| *previous != request.frame) {
            self.mark_dirty_locked(node, 0, Some(previous), None, true)?;
        }
        let mut progress = self.writer_progress.lock().unwrap_or_else(|e| e.into_inner());
        if !progress.get(&node).is_some_and(|state| state.frame == request.frame && state.width == request.canvas.0 && state.height == request.canvas.1) {
            progress.insert(node, WriterProgress::new(request.frame, request.canvas.0, request.canvas.1)?);
        }
        progress.get_mut(&node).ok_or("Writer preview state missing")?.update(request.region, raster)?;
        drop(progress);
        self.mark_dirty_locked(node, 0, Some(request.frame), Some(request.region), true)?;
        Ok(())
    }

    fn write_one(&self, node: NodeId, frame: i32, region: Region, sink: Option<&dyn ExternalSink>) -> Result<bool, String> {
        let _job = self.writer_job.try_lock().map_err(|_| "another Writer job is active")?;
        if !self.writer_eligible(node, frame)? { return Ok(false); }
        let request = RenderRequest { region, frame, canvas: (self.prepared.render.width, self.prepared.render.height) };
        self.validate_request(request)?;
        let generation = self.generation.load(Ordering::Acquire);
        let packet = self.writer_source_region(node, request, generation)?;
        if self.generation.load(Ordering::Acquire) != generation { return Err("render cancelled".into()); }
        if let Some(sink) = sink { sink.write(node, request, &packet)?; }
        self.commit_writer(node, request, generation, &packet, &|| false)?;
        Ok(true)
    }

    pub fn write_region_frame(&self, node: NodeId, frame: i32, region: Region, sink: &dyn ExternalSink) -> Result<bool, String> {
        self.require_disk_export()?;
        self.write_one(node, frame, region, Some(sink))
    }

    pub fn has_writer_preview_data(&self, writer: NodeId, frame: i32) -> bool {
        self.writer_progress.lock().unwrap_or_else(|e| e.into_inner()).get(&writer).is_some_and(|progress| progress.frame == frame)
    }

    pub fn preview_write_region_frame(&self, node: NodeId, frame: i32, region: Region) -> Result<bool, String> {
        if self.context != ExecutionContext::Preview { return Err("Writer preview stripes require the Preview execution context".into()); }
        self.write_one(node, frame, region, None)
    }

    fn writer_bands(&self, node: NodeId, frame: i32, sink: Option<&dyn ExternalSink>, cancelled: &AtomicBool) -> Result<usize, String> {
        let _job = self.writer_job.try_lock().map_err(|_| "another Writer job is active")?;
        if !self.writer_eligible(node, frame)? || cancelled.load(Ordering::Acquire) { return Ok(0); }
        let render = &self.prepared.render;
        let evaluated = self.prepared.graph.resolved_operation(node, frame, &self.context_node_at(frame)?)?;
        let NodeOp::Write { roi_rows, delay, .. } = &evaluated else { return Err(format!("node {node} is not a Write node")); };
        let (rows, delay) = ((*roi_rows).clamp(1, 256), (*delay).min(60_000));
        let canvas = (render.width, render.height);
        let region = Region { x: 0, y: 0, width: canvas.0, height: canvas.1 };
        self.validate_request(RenderRequest { region, frame, canvas })?;
        let generation = self.generation.load(Ordering::Acquire);
        {
            let _publication = self.publication.lock().unwrap_or_else(|e| e.into_inner());
            if self.generation.load(Ordering::Acquire) != generation { return Err("render cancelled".into()); }
            self.writer_progress.lock().unwrap_or_else(|e| e.into_inner()).remove(&node);
            self.mark_dirty_locked(node, 0, None, None, true)?;
        }
        if let Some(sink) = sink { sink.begin_frame(node, frame)?; }
        let executor = self.shared_worker();
        let stopped = || cancelled.load(Ordering::Acquire) || self.generation.load(Ordering::Acquire) != generation;
        let mut completed = 0;
        let result = crate::scheduler::bands(region, rows, self.branch_workers(node, true), &stopped, move |region| {
            if executor.generation.load(Ordering::Acquire) != generation { return Err("render cancelled".into()); }
            executor.writer_source_region(node, RenderRequest { region, frame, canvas }, generation)
        }, |region, packet| {
            if completed != 0 && !wait_between_stripes(delay, &stopped) { return Err("render cancelled".into()); }
            if stopped() { return Err("render cancelled".into()); }
            let request = RenderRequest { region, frame, canvas };
            if let Some(sink) = sink { sink.write(node, request, &packet)?; }
            self.commit_writer(node, request, generation, &packet, &stopped)?;
            completed += 1;
            Ok(())
        });
        if result.is_err() { if let Some(sink) = sink { sink.abort_frame(node, frame); } }
        match result {
            Ok(()) => Ok(completed),
            Err(reason) if reason == "render cancelled" && cancelled.load(Ordering::Acquire) && sink.is_none() => Ok(completed),
            Err(reason) => Err(reason),
        }
    }

    pub fn preview_write_frame_at(&self, node: NodeId, frame: i32, cancelled: &AtomicBool) -> Result<usize, String> {
        if self.context != ExecutionContext::Preview { return Err("Writer preview requires the Preview execution context".into()); }
        self.writer_bands(node, frame, None, cancelled)
    }

    pub fn write_memory_frame_at(&self, node: NodeId, frame: i32, sink: &dyn ExternalSink) -> Result<usize, String> {
        if self.context != ExecutionContext::MemoryExport { return Err("memory Writer requires the MemoryExport execution context".into()); }
        self.writer_bands(node, frame, Some(sink), &AtomicBool::new(false))
    }

    pub fn write_frame_at(&self, node: NodeId, frame: i32, sink: &dyn ExternalSink) -> Result<usize, String> {
        self.write_with_context(node, EvaluationContext::at_frame(frame), sink)
    }

    pub fn write_with_context(&self, node: NodeId, context: EvaluationContext, sink: &dyn ExternalSink) -> Result<usize, String> {
        self.require_disk_export()?;
        self.writer_bands(node, context.frame, Some(sink), &AtomicBool::new(false))
    }

    pub fn write_frame(&self, node: NodeId, sink: &dyn ExternalSink) -> Result<usize, String> {
        self.write_frame_at(node, self.prepared.render.frame, sink)
    }

    pub fn require_disk_export(&self) -> Result<(), String> {
        if self.context != ExecutionContext::DiskExport {
            return Err("Write may produce files only in DiskExport context".into());
        }
        Ok(())
    }

    fn validate_external_request(&self, request: RenderRequest) -> Result<(), String> {
        self.validate_internal_request(request)
    }

    fn validate_internal_request(&self, request: RenderRequest) -> Result<(), String> {
        if request.canvas.0 == 0 || request.canvas.1 == 0 || request.canvas.0 > 32768 || request.canvas.1 > 32768 {
            return Err("invalid source raster canvas size".into());
        }
        request.region.validate(request.canvas)?;
        if request.frame < self.prepared.render.first_frame || request.frame > self.prepared.render.last_frame {
            return Err(format!("frame {} is outside the prepared graph frame range", request.frame));
        }
        Ok(())
    }

    fn validate_request(&self, request: RenderRequest) -> Result<(), String> {
        self.validate_internal_request(request)?;
        if request.canvas != (self.prepared.render.width, self.prepared.render.height) {
            return Err("top-level request canvas must match the prepared output size".into());
        }
        Ok(())
    }

    fn evaluate(&self, node: NodeId, output: usize, request: RenderRequest, generation: u64) -> Result<Arc<Packet>, String> {
        cms::with_active(self.cms.clone(), || self.evaluate_inner(node, output, request, generation))
    }

    fn temporal_blank(_request: RenderRequest) -> Result<Arc<Packet>, String> {
        Ok(Arc::new(Packet::new()))
    }

    fn temporal_fallback(&self, push: &Node, request: RenderRequest, generation: u64) -> Result<Arc<Packet>, String> {
        if let Some(source) = push.inputs.get(1).copied().flatten() {
            let port = push.input_outputs.get(1).copied().unwrap_or(0);
            self.boundary_packet(source,port,request,generation,true)
        } else {
            Self::temporal_blank(request)
        }
    }

    fn evaluate_push(&self, instance: &Node, request: RenderRequest, generation: u64) -> Result<Arc<Packet>, String> {
        let NodeOp::Push { max_frames, fallback_frame } = &instance.op else { unreachable!() };
        let owner = (self.temporal_scope(instance.id), instance.id);
        if *fallback_frame == Some(request.frame) {
            let fallback_connected = instance.inputs.get(1).copied().flatten().is_some();
            let fallback = self.temporal_fallback(instance, request, generation)?;
            let Some(source) = instance.inputs.first().copied().flatten() else {
                return Ok(fallback);
            };
            let port = instance.input_outputs.first().copied().unwrap_or(0);
            let primary = self.boundary_packet(source,port,request,generation,true)?;
            let history = if fallback_connected {
                let mut combined = (*primary).clone();
                for (name, channel) in fallback.channels() {
                    if name == DIRTY_CHANNEL { continue; }
                    if matches!(channel, Channel::Raster(_) | Channel::RasterInfo(_)) {
                        combined.copy_channel_from(name, &fallback, name)?;
                    } else if combined.channel(name).is_none() {
                        combined.copy_channel_from(name, &fallback, name)?;
                    }
                }
                Arc::new(combined)
            } else { Arc::clone(&primary) };
            if self.generation.load(Ordering::Acquire) == generation {
                super::push_pull::save(owner, request.frame, request.region, request.canvas, Arc::clone(&history), *max_frames);
            }
            return Ok(if fallback_connected { history } else { fallback });
        }
        if let Some(packet) = super::push_pull::read(owner, request.frame, request.region, request.canvas) {
            return Ok(Arc::new(packet));
        }
        let Some(source) = instance.inputs.first().copied().flatten() else {
            return self.temporal_fallback(instance, request, generation);
        };
        let port = instance.input_outputs.first().copied().unwrap_or(0);
        let packet = self.boundary_packet(source,port,request,generation,true)?;
        if self.generation.load(Ordering::Acquire) == generation {
            super::push_pull::save(owner, request.frame, request.region, request.canvas, Arc::clone(&packet), *max_frames);
        }
        Ok(packet)
    }

    fn evaluate_pull(&self, instance: &Node, request: RenderRequest, generation: u64) -> Result<Arc<Packet>, String> {
        let NodeOp::Pull { source, offset } = &instance.op else { unreachable!() };
        let target = request.frame.checked_sub(i32::try_from(*offset).map_err(|_| "Pull offset exceeds i32")?).ok_or("Pull target frame overflow")?;
        let Some((push_id, _fallback_frame)) = super::push_pull::lookup(&self.prepared.graph, source)? else {
            return Self::temporal_blank(request);
        };
        let push = self.prepared.graph.node(push_id).ok_or_else(|| format!("missing Push {push_id}"))?;
        let requested = RenderRequest { frame: target, ..request };
        let owner = (self.temporal_scope(push_id), push_id);
        if let Some(packet) = super::push_pull::read(owner, target, request.region, request.canvas) {
            return Ok(Arc::new(packet));
        }
        if *offset > 0 && target >= self.prepared.render.first_frame && target <= self.prepared.render.last_frame {
            let first = self.prepared.render.first_frame;
            let mut begin = first;
            for frame in (first..target).rev() {
                if super::push_pull::read(owner, frame, request.region, request.canvas).is_some() {
                    begin = frame + 1;
                    break;
                }
            }
            for frame in begin..=target {
                let earlier = RenderRequest { frame, ..request };
                self.evaluate(push_id, 0, earlier, generation)?;
            }
            if let Some(packet) = super::push_pull::read(owner, target, request.region, request.canvas) {
                return Ok(Arc::new(packet));
            }
        }
        let fallback_request = if target < self.prepared.render.first_frame || target > self.prepared.render.last_frame { request } else { requested };
        self.temporal_fallback(push, fallback_request, generation)
    }

    fn evaluate_inner(&self, node: NodeId, output: usize, request: RenderRequest, generation: u64) -> Result<Arc<Packet>, String> {
        self.validate_internal_request(request)?;
        if self.prepared.graph.node(node).is_some_and(|entry| matches!(entry.op, NodeOp::Push { .. } | NodeOp::Pull { .. })) {
            let full_region = Region { x: 0, y: 0, width: request.canvas.0, height: request.canvas.1 };
            if request.region != full_region {
                let complete = self.evaluate(node, output, RenderRequest { region: full_region, ..request }, generation)?;
                let subset = super::push_pull::subset(&[complete], request.region).ok_or("temporal packet does not cover requested region")?;
                return Ok(Arc::new(subset));
            }
        }
        let active_key = (Arc::as_ptr(&self.prepared) as usize, node, output, request.frame);
        let _active = ActiveEvaluation::enter(active_key)?;
        if self.generation.load(Ordering::Acquire) != generation {
            return Err("render invalidated while evaluating".into());
        }
        let source_instance = self.prepared.graph.node(node).ok_or_else(|| format!("missing node {node}"))?;
        let mut animated_instance = source_instance.clone();
        animated_instance.op = self.resolved_render_op(&self.prepared.graph,source_instance.id,request.frame,&self.context_node_at(request.frame)?,&[])?;
        let instance = &animated_instance;
        if output >= instance.outputs.len() {
            return Err(format!("node {node} has no output {output}"));
        }
        let request = if !instance.disabled && output == 1 && matches!(&instance.op, NodeOp::PolyCurve { .. } | NodeOp::SdfMeta { .. }) { RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, canvas: (self.prepared.render.width, self.prepared.render.height), ..request } } else { request };
        let key = CacheKey { node, output, frame: request.frame, region: request.region, canvas: request.canvas };
        let particle_data_key = matches!(&instance.op, NodeOp::ParticleEmit { .. } | NodeOp::ParticleSimulate { .. } | NodeOp::ParticleModify { .. }).then(|| CacheKey { region: Region { x: 0, y: 0, width: 1, height: 1 }, ..key });
        let flight_key = if matches!(&instance.op, NodeOp::ParticleModify { .. }) { particle_data_key.unwrap_or(key) } else { key };
        let flight = {
            let mut flights = self.flights.lock().unwrap_or_else(|e| e.into_inner());
            if flights.len() >= DEFAULT_CACHE_ENTRIES { flights.retain(|_, value| value.strong_count() != 0); }
            if let Some(existing) = flights.get(&flight_key).and_then(Weak::upgrade) { existing } else {
                let created = Arc::new(Mutex::new(()));
                flights.insert(flight_key, Arc::downgrade(&created));
                created
            }
        };
        let _flight = flight.lock().unwrap_or_else(|e| e.into_inner());
        let (stamp, source_generation) = {
            let _publication = self.publication.lock().unwrap_or_else(|e| e.into_inner());
            if self.generation.load(Ordering::Acquire) != generation { return Err("render invalidated while evaluating".into()); }
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(shared) = particle_data_key.filter(|shared| *shared != key).and_then(|shared| cache.get(&shared)) {
                if !shared.channels().values().any(|channel| matches!(channel, Channel::Raster(_) | Channel::RasterInfo(_))) {
                    drop(cache);
                    self.note_cache_hit(request.frame, node);
                    return Ok(shared);
                }
            }
            if let Some(hit) = cache.get(&key) {
                let valid_temporal = !matches!(&instance.op, NodeOp::Push { .. }) || super::push_pull::read((self.temporal_scope(node), node), request.frame, request.region, request.canvas).is_some();
                if valid_temporal { drop(cache); self.note_cache_hit(request.frame, node); return Ok(hit); }
            }
            drop(cache);
            (self.ensure_dirty_stamp(node, output), self.source_generation.load(Ordering::Acquire))
        };
        let _node_timer = (self.diagnostics_enabled && !(!instance.disabled && matches!(&instance.op, NodeOp::Blur { .. }) && self.registry.supports_builtin_parallelism())).then(|| NodeTimer { executor: self, node, frame: request.frame, start: Instant::now() });
        if matches!(instance.op, NodeOp::Viewer) {
            return Err(format!("Viewer {node} has no output ports"));
        }
        let mut baseline: Option<Arc<Packet>> = None;
        let mut input_origins: Vec<(usize, Arc<Packet>)> = Vec::new();
        let result = if matches!(instance.op, NodeOp::Write { .. }) && !instance.disabled {
            let progress = self.writer_progress.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let raster = if let Some(state) = progress.get(&node).filter(|state| state.frame == request.frame) {
                state.region(request.region)?
            } else {
                let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("Writer preview size overflow")?;
                composition_node_api::Raster::new(request.region, vec![Pixel::from_straight([0.0, 0.0, 0.0, 1.0]); count])?
            };
            let mut packet = Packet::new();
            packet.insert(RASTER_CHANNEL, composition_node_api::Channel::Raster(raster))?;
            Arc::new(packet)
        } else if instance.disabled {
            if output != 0 {
                return Err(format!("disabled node {node} cannot provide auxiliary output {output}"));
            }
            if let Some(upstream) = instance.inputs.first().and_then(|source| *source) {
                let socket = instance.input_outputs.first().copied().unwrap_or(0);
                self.evaluate(upstream, socket, request, generation)?
            } else {
                let count = (request.region.width as usize).checked_mul(request.region.height as usize).ok_or("disabled raster size overflow")?;
                let mut packet = Packet::new();
                packet.insert(RASTER_CHANNEL, composition_node_api::Channel::Raster(composition_node_api::Raster::new(request.region, vec![Pixel::from_straight([0.0, 0.0, 0.0, 1.0]); count])?))?;
                Arc::new(packet)
            }
        } else if matches!(&instance.op, NodeOp::Blur { .. }) && self.registry.supports_builtin_parallelism() {
            let mut packet=(*self.deferred_packet(node,output,request,generation,None)?.ok_or("Blur has no raster input")?).clone();
            let source=instance.inputs.first().copied().flatten().ok_or("Blur requires input")?;
            let port=instance.input_outputs.first().copied().unwrap_or(0);
            let auxiliary=self.output_descriptions(source)?.get(port).is_some_and(|d|d.channels.iter().any(|c|!matches!(c.contract,ChannelContract::Raster(_) | ChannelContract::RasterInfo | ChannelContract::Dirty) && c.name != composition_node_api::SIZE_CHANNEL));
            if auxiliary {
                let raw=self.evaluate(source,port,RenderRequest{region:Region{x:0,y:0,width:1,height:1},..request},generation)?;
                for (name,channel) in raw.channels() { if !matches!(channel,Channel::Raster(_) | Channel::RasterInfo(_) | Channel::Dirty(_)) && packet.channel(name).is_none() { packet.copy_channel_from(name,&raw,name)?; } }
                baseline=Some(raw);
            }
            Arc::new(packet)
        } else if matches!(&instance.op, NodeOp::Push { .. }) {
            self.evaluate_push(instance, request, generation)?
        } else if matches!(&instance.op, NodeOp::Pull { .. }) {
            self.evaluate_pull(instance, request, generation)?
        } else if matches!(&instance.op, NodeOp::Container { .. }) {
            self.evaluate_container(instance, output, request, generation)?
        } else {
            let kernel = self.registry.get(&instance.op).ok_or_else(|| format!("node {} has no registered kernel", instance.id))?;
            let resolver = InputResolver { executor: self, node, generation, source_generation, requested: request, observed: Mutex::new(BTreeMap::new()) };
            let packet = Arc::new(kernel.evaluate(instance, output, request, &resolver)?);
            let seen = resolver.observed.lock().unwrap_or_else(|error| error.into_inner());
            baseline = seen.get(&0).or_else(|| seen.values().next()).cloned();
            input_origins = seen.iter().map(|(slot, packet)| (*slot, Arc::clone(packet))).collect();
            packet
        };
        if self.generation.load(Ordering::Acquire) != generation {
            return Err("render invalidated while evaluating".into());
        }
        for channel in result.channels().values() {
            if let composition_node_api::Channel::Raster(raster) = channel {
                raster.region.validate(request.canvas)?;
                let includes_x = raster.region.x <= request.region.x && raster.region.x.saturating_add(raster.region.width) >= request.region.x.saturating_add(request.region.width);
                let includes_y = raster.region.y <= request.region.y && raster.region.y.saturating_add(raster.region.height) >= request.region.y.saturating_add(request.region.height);
                if !includes_x || !includes_y {
                    return Err(format!("node {node} returned a raster which does not cover its requested ROI"));
                }
            }
        }
        // A bypassed output also gets its own dirty timestamp, rather than
        // exposing the upstream output's timestamp.
        let mut result = (*result).clone();
        if result.channel(RASTER_CHANNEL).is_some() || result.channel("RGBA").is_some() {
            let format = self.output_descriptions(node)?.get(output).and_then(|description| description.channels.iter().find_map(|channel| match &channel.contract {
                ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format.clone()),
                _ => None,
            })).unwrap_or_else(|| RasterFormat::rgba32f(Some([request.canvas.0, request.canvas.1])));
            let dimensions = composition_node_api::packet_size(&result).or(format.dimensions).unwrap_or([request.canvas.0, request.canvas.1]);
            let ndc = result.raster_info().and_then(|info| info.ndc_bounds);
            let crop = result.raster_info().and_then(|info| info.crop_bounds);
            let mut info = RasterInfo::new(format, dimensions)?;
            info.ndc_bounds = ndc;
            info.crop_bounds = crop;
            result.set_raster_info(info)?;
        }
        let changed = if instance.disabled || matches!(&instance.op, NodeOp::Pull { .. } | NodeOp::Container { .. }) {
            Vec::new()
        } else if let NodeOp::Push { fallback_frame, .. } = &instance.op {
            if *fallback_frame == Some(request.frame) {
                result.channels().iter().filter_map(|(name, channel)| {
                    (name != DIRTY_CHANNEL && matches!(channel, Channel::Raster(_) | Channel::RasterInfo(_))).then(|| name.clone())
                }).collect()
            } else { Vec::new() }
        } else {
            result.changed_channels(baseline.as_deref())
        };
        result.set_dirty_channels(changed);
        result.set_dirty(stamp);
        // Creation metadata is independent from dirty/last-change status.
        // Channel payloads stay Arc-backed; only small sidecar records are copied.
        let created = ChannelOrigin {
            creator_node: node,
            frame: request.frame,
            composition_time_seconds: self.context_node_at(request.frame)?.time(),
            created_unix_ns: DirtyStamp::now(0).timestamp_unix_ns,
        };
        let channel_names: Vec<String> = result.channels().keys().cloned().collect();
        for name in &channel_names {
            if result.channel_origin(name).is_some() { continue; }
            if name == DIRTY_CHANNEL {
                result.set_channel_origin(name, created.clone())?;
                continue;
            }
            let channel = result.channel(name).ok_or("channel disappeared during provenance assignment")?;
            // The highest-indexed connected input takes precedence, just as in DataMerge.
            let inherited = input_origins.iter().rev().find_map(|(_, parent)| {
                parent.channel(name).filter(|candidate| candidate.same_data(channel)).and_then(|_| parent.channel_origin(name))
            }).or_else(|| {
                input_origins.iter().rev().find_map(|(_, parent)| parent.channel(name).and_then(|_| parent.channel_origin(name)))
            });
            result.set_channel_origin(name, inherited.cloned().unwrap_or_else(|| created.clone()))?;
        }
        let dirty_names = result.dirty_channels().unwrap_or(&[]).to_vec();
        for name in &channel_names {
            if dirty_names.contains(name) {
                result.set_channel_last_modified(name, ChannelModification { node, frame: request.frame, composition_time_seconds: created.composition_time_seconds, timestamp_unix_ns: created.created_unix_ns })?;
            } else if result.channel_last_modified(name).is_none() {
                if let Some(inherited) = input_origins.iter().rev().find_map(|(_, parent)| parent.channel_last_modified(name)) {
                    result.set_channel_last_modified(name, inherited.clone())?;
                }
            }
        }
        let result = Arc::new(result);
        let _publication = self.publication.lock().unwrap_or_else(|e| e.into_inner());
        if self.generation.load(Ordering::Acquire) != generation || self.dirty_stamp(node, output).map(|s| s.revision) != Some(stamp.revision) {
            return Err("render invalidated while evaluating".into());
        }
        let shared = particle_data_key.filter(|_| !result.channels().values().any(|channel| matches!(channel, Channel::Raster(_) | Channel::RasterInfo(_))));
        self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(shared.unwrap_or(key), Arc::clone(&result));
        Ok(result)
    }
}

struct InputResolver<'a> {
    executor: &'a PacketExecutor,
    node: NodeId,
    generation: u64,
    source_generation: u64,
    requested: RenderRequest,
    observed: Mutex<BTreeMap<usize, Arc<Packet>>>,
}

impl UpstreamRequests for InputResolver<'_> {
    fn input(&self, slot: usize, request: RenderRequest) -> Result<Arc<Packet>, String> {
        let instance = self.executor.prepared.graph.node(self.node).ok_or_else(|| format!("missing node {}", self.node))?;
        let upstream = instance.inputs.get(slot).ok_or_else(|| format!("node {} has no input socket {slot}", self.node))?.ok_or_else(|| format!("node {} input socket {slot} is not connected", self.node))?;
        let output = instance.input_outputs.get(slot).copied().unwrap_or(0);
        let pixel_boundary = matches!(&instance.op, NodeOp::Ofx { .. } | NodeOp::Fit { .. } | NodeOp::Write { .. } | NodeOp::Displace { .. } | NodeOp::Symmetry { .. } | NodeOp::Line { .. } | NodeOp::Shape { .. } | NodeOp::Ramp { .. } | NodeOp::PolyCurve { .. } | NodeOp::CurveRegion { .. } | NodeOp::Background { .. } | NodeOp::Checkerboard { .. } | NodeOp::Merge { .. } | NodeOp::Over | NodeOp::Flip { .. } | NodeOp::Grade { .. } | NodeOp::ColorCorrect { .. } | NodeOp::Exposure { .. } | NodeOp::Invert | NodeOp::AlphaMult { .. } | NodeOp::ChannelShuffle { .. } | NodeOp::RasterMix { .. } | NodeOp::ChannelMath { .. }) || (matches!(&instance.op,NodeOp::ParticleRender { .. }) && slot == 1);
        let packet = if pixel_boundary { self.executor.boundary_packet(upstream,output,request,self.generation,!matches!(&instance.op,NodeOp::Ofx { .. }))? }
            else { self.executor.evaluate(upstream, output, request, self.generation)? };
        self.observed.lock().unwrap_or_else(|error| error.into_inner()).entry(slot).or_insert_with(|| Arc::clone(&packet));
        Ok(packet)
    }

    fn input_image(&self, slot:usize, request:RenderRequest)->Result<Arc<Packet>,String> {
        let instance=self.executor.prepared.graph.node(self.node).ok_or("missing raster consumer")?;
        let source=instance.inputs.get(slot).copied().flatten().ok_or("missing image input")?;
        let port=instance.input_outputs.get(slot).copied().unwrap_or(0);
        let packet=self.executor.boundary_packet(source,port,request,self.generation,true)?;
        self.observed.lock().unwrap_or_else(|e|e.into_inner()).entry(slot).or_insert_with(||packet.clone());
        Ok(packet)
    }

    fn input_curve_data(&self, slot: usize, request: RenderRequest) -> Result<Arc<Packet>, String> {
        let instance = self.executor.prepared.graph.node(self.node).ok_or_else(|| format!("missing node {}", self.node))?;
        let source = instance.inputs.get(slot).copied().flatten().ok_or_else(|| format!("node {} input socket {slot} is not connected", self.node))?;
        let upstream = self.executor.prepared.graph.node(source).ok_or_else(|| format!("missing node {source}"))?;
        let mut output = instance.input_outputs.get(slot).copied().unwrap_or(0);
        if !upstream.disabled && output == 0 && matches!(&upstream.op, NodeOp::PolyCurve { .. }) { output = 1; }
        self.executor.evaluate(source, output, RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, ..request }, self.generation)
    }

    fn external(&self, node: NodeId, request: RenderRequest) -> Result<Option<Arc<Packet>>, String> {
        if node != self.node {
            return Err("a node can request external data only for itself".into());
        }
        self.executor.validate_external_request(request)?;
        self.executor.source.read(node, request).map(|value| value.map(Arc::new))
    }

    fn external_curves(&self, node: NodeId, request: RenderRequest) -> Result<Option<Arc<Vec<craft_nurbs::CurveFile>>>, String> {
        if node != self.node { return Err("a node can request external curves only for itself".into()); }
        self.executor.validate_external_request(request)?;
        self.executor.source.read_curves(node, request.frame)
    }

    fn context_node(&self, request: RenderRequest) -> Result<ContextNode, String> {
        self.executor.context_node_at(request.frame)
    }

    fn generation(&self) -> u64 { self.source_generation }

    fn project_canvas(&self) -> Option<[u32; 2]> { Some([self.executor.prepared.render.width, self.executor.prepared.render.height]) }

    fn input_output_description(&self, slot: usize) -> Result<Option<OutputDescription>, String> {
        let instance = self.executor.prepared.graph.node(self.node).ok_or_else(|| format!("missing node {}", self.node))?;
        let Some(upstream) = instance.inputs.get(slot).ok_or_else(|| format!("node {} has no input socket {slot}", self.node))? else {
            return Ok(None);
        };
        let output = instance.input_outputs.get(slot).copied().unwrap_or(0);
        if output == 1 { if let Some(description) = self.executor.geometry_description(*upstream)? { return Ok(Some(description)); } }
        Ok(self.executor.output_descriptions(*upstream)?.into_iter().nth(output))
    }
}

use super::{send_event, Frame, ImageRegion, RegionSource, RenderEngine, RenderEvent, RenderStream, RenderStripe};
use std::thread;

pub struct RegionSourceAdapter {
    pub source: Arc<dyn RegionSource>,
}

impl ExternalSource for RegionSourceAdapter {
    fn supports_parallel_roi(&self) -> bool { self.source.supports_parallel_roi() }
    fn describe_raster(&self, node: NodeId) -> Result<Option<RasterFormat>, String> {
        self.source.describe_raster(node)
    }

    fn read_curves(&self, node: NodeId, frame: i32) -> Result<Option<Arc<Vec<craft_nurbs::CurveFile>>>, String> {
        self.source.read_native_curves(node, frame)
    }


    fn describe_native_curves(&self, node: NodeId) -> Result<bool, String> {
        self.source.read_native_curves(node, 1).map(|curves| curves.is_some())
    }

    fn read(&self, node: NodeId, request: RenderRequest) -> Result<Option<Packet>, String> {
        let roi = request.region;
        let region = ImageRegion { x: roi.x, y: roi.y, width: roi.width, height: roi.height };
        let Some(frame) = self.source.read_region(node, region, request.canvas)? else { return Ok(None) };
        if frame.width != roi.width || frame.height != roi.height {
            return Err(format!("external source {node} returned unexpected dimensions"));
        }
        let mut packet = Packet::new();
        packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(roi, frame.pixels.clone())?))?;
        if let Some(curves) = self.source.read_native_curves(node, request.frame)? {
            packet.insert(NATIVE_CURVES_CHANNEL, Channel::NativeCurves(curves))?;
        }
        Ok(Some(packet))
    }
}

fn pixels_for_region(raster: &Raster, region: Region) -> Result<Vec<Pixel>, String> {
    if raster.region.x > region.x || raster.region.y > region.y || raster.region.x.saturating_add(raster.region.width) < region.x.saturating_add(region.width) || raster.region.y.saturating_add(raster.region.height) < region.y.saturating_add(region.height) {
        return Err("source raster does not cover requested ROI".into());
    }
    if raster.region == region {
        return Ok(raster.pixels.to_vec());
    }
    let count = (region.width as usize).checked_mul(region.height as usize).ok_or("ROI pixel count overflow")?;
    let mut pixels = Vec::with_capacity(count);
    let start_x = (region.x - raster.region.x) as usize;
    let start_y = (region.y - raster.region.y) as usize;
    for row in start_y..start_y + region.height as usize {
        let first = row * raster.region.width as usize + start_x;
        pixels.extend_from_slice(&raster.pixels[first..first + region.width as usize]);
    }
    Ok(pixels)
}

impl PacketExecutor {
    fn branch_parallel(&self, node: NodeId, writer_input: bool) -> bool {
        if !self.registry.supports_builtin_parallelism() || !self.source.supports_parallel_roi() { return false; }
        let mut pending = vec![node];
        let mut seen = HashSet::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) { continue; }
            let Some(instance) = self.prepared.graph.node(id) else { return false; };
            if matches!(instance.op, NodeOp::Container { .. }) || (matches!(instance.op, NodeOp::Write { .. }) && !(writer_input && id == node)) { return false; }
            pending.extend(instance.inputs.iter().flatten().copied());
        }
        true
    }

    fn branch_has_temporal_feedback(&self, node: NodeId) -> bool {
        let mut pending = vec![node];
        let mut visited = HashSet::new();
        let mut push = false;
        let mut pull = false;
        while let Some(id) = pending.pop() {
            if !visited.insert(id) { continue; }
            let Some(instance) = self.prepared.graph.node(id) else { return false; };
            push |= matches!(instance.op, NodeOp::Push { .. });
            pull |= matches!(instance.op, NodeOp::Pull { .. });
            if push && pull { return true; }
            pending.extend(instance.inputs.iter().flatten().copied());
        }
        false
    }

    fn branch_workers(&self, node: NodeId, writer_input: bool) -> usize {
        if self.branch_parallel(node, writer_input) { self.prepared.render.workers } else { 1 }
    }

    fn raster_band(&self, node: NodeId, output: usize, frame: i32, canvas: (u32, u32), region: Region, generation: u64) -> Result<(Vec<Pixel>, Option<[u32; 4]>), String> {
        let packet = if self.prepared.graph.node(node).is_some_and(|n| matches!(n.op, NodeOp::Viewer)) {
            self.viewer_input_at(node, frame, region, generation)?
        } else {
            self.image_packet(node, output, RenderRequest { region, frame, canvas }, generation)?
        };
        let crop = packet.raster_info().and_then(|info| info.crop_bounds);
        let raster = packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))?;
        Ok((pixels_for_region(raster, region)?, crop))
    }

    pub(crate) fn raster_bands<C, E>(&self, node: NodeId, output: usize, frame: i32, canvas: (u32, u32), region: Region, rows: u32, cancelled: C, mut emit: E) -> Result<(), String>
    where C: Fn() -> bool, E: FnMut(Region, Vec<Pixel>, Option<[u32; 4]>) -> Result<(), String> {
        self.validate_internal_request(RenderRequest { region, frame, canvas })?;
        let generation = self.generation.load(Ordering::Acquire);
        let workers = self.branch_workers(node, false);
        let watch_writer = !self.branch_parallel(node, false);
        let writer_epoch = self.writer_epoch.load(Ordering::Acquire);
        let executor = self.shared_worker();
        crate::scheduler::bands(region, rows, workers, || cancelled() || self.generation.load(Ordering::Acquire) != generation || (watch_writer && self.writer_epoch.load(Ordering::Acquire) != writer_epoch), move |band| {
            executor.raster_band(node, output, frame, canvas, band, generation)
        }, |band, (pixels, crop)| emit(band, pixels, crop))
    }

    pub fn render_raster_frame(&self, node: NodeId, output: usize, frame: i32, region: Region, native: bool) -> Result<(Vec<Pixel>, Option<[u32; 4]>), String> {
        let canvas = if native { let [w, h] = self.native_raster_size(node, output)?; (w, h) } else { (self.prepared.render.width, self.prepared.render.height) };
        self.validate_internal_request(RenderRequest { region, frame, canvas })?;
        let generation = self.generation.load(Ordering::Acquire);
        let parallel = self.branch_parallel(node, false);
        let writer_epoch = self.writer_epoch.load(Ordering::Acquire);
        let stopped = || self.generation.load(Ordering::Acquire) != generation || (!parallel && self.writer_epoch.load(Ordering::Acquire) != writer_epoch);
        let feedback_snapshot = region.x == 0 && region.y == 0 && region.width == canvas.0 && region.height == canvas.1 && u64::from(region.width) * u64::from(region.height) <= 4_194_304 && self.branch_has_temporal_feedback(node);
        let rows = if parallel && !feedback_snapshot { self.prepared.render.stripe_rows } else { region.height };
        let mut pixels = Vec::with_capacity(region.width as usize * region.height as usize);
        let mut metadata = None;
        let mut inconsistent = false;
        self.raster_bands(node, output, frame, canvas, region, rows, &stopped, |_, band, crop| {
            if metadata.is_some_and(|previous| previous != crop) { inconsistent = true; }
            metadata = Some(crop);
            pixels.extend(band);
            Ok(())
        })?;
        if inconsistent {
            pixels = Vec::new();
            self.raster_bands(node, output, frame, canvas, region, region.height, &stopped, |_, band, crop| {
                pixels = band;
                metadata = Some(crop);
                Ok(())
            })?;
        }
        if stopped() { return Err("render cancelled".into()); }
        Ok((pixels, metadata.flatten()))
    }

    pub fn rgba_region(&self, node: NodeId, output: usize, region: Region) -> Result<Vec<Pixel>, String> {
        self.rgba_region_frame(node, output, self.prepared.render.frame, region)
    }

    pub fn rgba_region_frame(&self, node: NodeId, output: usize, frame: i32, region: Region) -> Result<Vec<Pixel>, String> {
        let request = RenderRequest { region, frame, canvas:(self.prepared.render.width,self.prepared.render.height) };
        self.validate_request(request)?;
        let packet = self.image_packet(node, output, request, self.generation.load(Ordering::Acquire))?;
        let raster = packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA"))?;
        pixels_for_region(raster, region)
    }
}

pub fn render_prepared_pull(prepared: Arc<PreparedGraph>, source: Arc<dyn ExternalSource>) -> Result<Frame, String> {
    let context = EvaluationContext::at_frame(prepared.render.frame);
    render_prepared_pull_with_context(prepared, source, context)
}

pub fn render_prepared_pull_with_context(prepared: Arc<PreparedGraph>, source: Arc<dyn ExternalSource>, context: EvaluationContext) -> Result<Frame, String> {
    let render = &prepared.render;
    let (width, height, output) = (render.width, render.height, render.output);
    let executor = PacketExecutor::new(Arc::clone(&prepared), source)?;
    let (pixels, _) = executor.render_raster_frame(output, 0, context.frame, Region { x: 0, y: 0, width, height }, false)?;
    Ok(Frame { width, height, pixels })
}

impl RenderEngine {
    pub fn submit_pull(&self, prepared: Arc<PreparedGraph>, source: Arc<dyn ExternalSource>) -> RenderStream {
        let context = EvaluationContext::at_frame(prepared.render.frame);
        self.submit_pull_with_context(prepared, source, context)
    }

    pub fn submit_pull_with_context(&self, prepared: Arc<PreparedGraph>, source: Arc<dyn ExternalSource>, context: EvaluationContext) -> RenderStream {
        let revision = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let generation = Arc::clone(&self.generation);
        let (sender, receiver) = mpsc::sync_channel(2);
        let color = cms::active();
        thread::spawn(move || cms::with_active(color, || {
            let result = (|| {
                let render = &prepared.render;
                let (width, height, stripe_rows, output) = (render.width, render.height, render.stripe_rows, render.output);
                let executor = PacketExecutor::new(Arc::clone(&prepared), source)?;
                executor.raster_bands(output, 0, context.frame, (width, height), Region { x: 0, y: 0, width, height }, stripe_rows, || generation.load(Ordering::Acquire) != revision, |region, pixels, _| {
                    let stripe = RenderStripe { revision, region: ImageRegion { x: region.x, y: region.y, width: region.width, height: region.height }, pixels };
                    send_event(&sender, RenderEvent::Stripe(stripe), &generation, revision)
                })?;
                Ok::<(), String>(())
            })();
            let event = match result {
                Ok(()) => RenderEvent::Completed { revision },
                Err(reason) if generation.load(Ordering::Acquire) != revision || reason == "render cancelled" => RenderEvent::Cancelled { revision },
                Err(reason) => RenderEvent::Failed { revision, reason },
            };
            if generation.load(Ordering::Acquire) == revision {
                let _ = send_event(&sender, event, &generation, revision);
            } else {
                let _ = sender.try_send(event);
            }
        }));
        RenderStream { revision, receiver, generation: Arc::clone(&self.generation) }
    }
}

#[cfg(test)]
mod node_contract_tests {
    use super::*;
    use composition_core::{AlphaMode, BoundaryMode, Frame, Graph, NodeOp, Pixel, RenderSettings, SampleFormat};

    struct ConcurrentSource {
        reads: std::sync::atomic::AtomicUsize,
        active: std::sync::atomic::AtomicUsize,
        peak: std::sync::atomic::AtomicUsize,
        first_read: Option<Arc<std::sync::Barrier>>,
    }

    impl ExternalSource for ConcurrentSource {
        fn supports_parallel_roi(&self) -> bool { true }
        fn describe_raster(&self, _node: NodeId) -> Result<Option<RasterFormat>, String> {
            Ok(Some(RasterFormat::rgba32f(Some([12, 37]))))
        }
        fn read(&self, _node: NodeId, request: RenderRequest) -> Result<Option<Packet>, String> {
            let index = self.reads.fetch_add(1, Ordering::AcqRel);
            let active = self.active.fetch_add(1, Ordering::AcqRel) + 1;
            self.peak.fetch_max(active, Ordering::Relaxed);
            if index == 0 {
                if let Some(barrier) = &self.first_read { barrier.wait(); barrier.wait(); }
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
            let mut pixels = Vec::new();
            for y in request.region.y..request.region.y + request.region.height {
                for x in request.region.x..request.region.x + request.region.width {
                    pixels.push(Pixel::from_straight([x as f32 / 12.0, y as f32 / 37.0, 0.2, 0.6]));
                }
            }
            self.active.fetch_sub(1, Ordering::AcqRel);
            let mut packet = Packet::new();
            packet.insert(RASTER_CHANNEL, Channel::Raster(composition_node_api::Raster::new(request.region, pixels)?))?;
            Ok(Some(packet))
        }
    }

    fn concurrent_source(barrier: Option<Arc<std::sync::Barrier>>) -> Arc<ConcurrentSource> {
        Arc::new(ConcurrentSource { reads: std::sync::atomic::AtomicUsize::new(0), active: std::sync::atomic::AtomicUsize::new(0), peak: std::sync::atomic::AtomicUsize::new(0), first_read: barrier })
    }

    #[test]
    fn viewer_parallel_bands_match_serial_and_full_roi() {
        let mut graph = Graph::new();
        let input = graph.add(NodeOp::ImageInput, "Input").unwrap();
        let invert = graph.add(NodeOp::Invert, "Invert").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(input, invert, 0).unwrap();
        graph.connect(invert, viewer, 0).unwrap();
        let region = Region { x: 0, y: 0, width: 12, height: 37 };
        let mut expected = None;
        for workers in [1, 2, 4, 8] {
            let mut settings = RenderSettings::for_output(viewer, 12, 37);
            settings.stripe_rows = 5;
            settings.workers = workers;
            let source = concurrent_source(None);
            let prepared = Arc::new(PreparedGraph::new(graph.clone(), settings).unwrap());
            let executor = PacketExecutor::new(prepared, source.clone()).unwrap();
            let actual = executor.render_raster_frame(viewer, 0, 1, region, false).unwrap();
            let peak = source.peak.load(Ordering::Acquire);
            assert!(peak <= workers);
            if workers == 1 { assert_eq!(peak, 1); }
            assert_eq!(actual, executor.view_pixels_frame_with_info(viewer, 1, region).unwrap());
            if let Some(previous) = &expected { assert_eq!(previous, &actual); } else { expected = Some(actual); }
        }
    }

    #[test]
    fn invalidation_during_read_rejects_stale_cache_insert() {
        let mut graph = Graph::new();
        let input = graph.add(NodeOp::ImageInput, "Input").unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(input, 12, 37)).unwrap());
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let source = concurrent_source(Some(barrier.clone()));
        let executor = Arc::new(PacketExecutor::new(prepared, source.clone()).unwrap());
        let region = Region { x: 0, y: 0, width: 12, height: 5 };
        let worker = executor.clone();
        let running = std::thread::spawn(move || worker.request_frame(input, 0, 1, region));
        barrier.wait();
        executor.mark_output_dirty(input, 0, Some(1), Some(region)).unwrap();
        barrier.wait();
        assert!(running.join().unwrap().is_err());
        assert_eq!(executor.cache_stats().entries, 0);
        executor.request_frame(input, 0, 1, region).unwrap();
        assert_eq!(source.reads.load(Ordering::Acquire), 2);
    }

    #[test]
    fn per_node_diagnostics_distinguish_execution_from_cached_request() {
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Background { rgba: [0.1, 0.2, 0.3, 1.0], width: 4, height: 4 }, "BG").unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(id, 4, 4)).unwrap());
        let executor = PacketExecutor::new(prepared, Arc::new(NoRasterAccess)).unwrap().with_node_diagnostics(true);
        let roi = Region { x: 0, y: 0, width: 4, height: 4 };
        executor.request_frame(id, 0, 1, roi).unwrap();
        executor.request_frame(id, 0, 1, roi).unwrap();
        let all = executor.node_diagnostics();
        let result = all.get(&(1, id)).unwrap();
        assert_eq!(result.executions, 1);
        assert_eq!(result.cache_hits, 1);
    }

    #[test]
    fn concurrent_identical_requests_share_cached_packet() {
        let mut graph = Graph::new();
        let input = graph.add(NodeOp::ImageInput, "Input").unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(input, 12, 37)).unwrap());
        let source = concurrent_source(None);
        let executor = Arc::new(PacketExecutor::new(prepared, source.clone()).unwrap());
        let region = Region { x: 0, y: 0, width: 12, height: 5 };
        let first = executor.clone();
        let second = executor.clone();
        let a = std::thread::spawn(move || first.request_frame(input, 0, 1, region).unwrap());
        let b = std::thread::spawn(move || second.request_frame(input, 0, 1, region).unwrap());
        assert!(Arc::ptr_eq(&a.join().unwrap(), &b.join().unwrap()));
        assert_eq!(source.reads.load(Ordering::Acquire), 1);
    }

    #[test]
    fn writer_and_viewer_endpoints_report_their_own_execution() {
        let (executor, reader, viewer, writer, _prepared)=setup();
        let executor=executor.with_node_diagnostics(true);
        let sink=Writer(Mutex::new(Vec::new()));
        assert_eq!(executor.write_frame_at(writer,1,&sink).unwrap(),3);
        executor.view_pixels_frame(viewer,1,Region{x:0,y:0,width:4,height:2}).unwrap();
        let stats=executor.node_diagnostics();
        assert_eq!(stats.get(&(1,writer)).unwrap().executions,3);
        assert_eq!(stats.get(&(1,viewer)).unwrap().executions,1);
        assert!(stats.get(&(1,reader)).unwrap().executions>0);
    }

    #[test]
    fn writer_progress_does_not_cancel_sibling_bands() {
        let (executor, _reader, _viewer, writer, _prepared) = setup();
        let before = executor.generation.load(Ordering::Acquire);
        let sink = Writer(Mutex::new(Vec::new()));
        assert_eq!(executor.write_frame_at(writer, 1, &sink).unwrap(), 3);
        assert_eq!(executor.generation.load(Ordering::Acquire), before);
        let stripes = sink.0.lock().unwrap();
        assert_eq!(stripes.iter().map(|(_, roi, _)| (roi.y, roi.height)).collect::<Vec<_>>(), vec![(0, 2), (2, 2), (4, 1)]);
    }

    #[test]
    fn writer_delay_zero_and_cancellation_are_immediate() {
        let cancelled = AtomicBool::new(true);
        assert!(!wait_between_stripes(1500, || cancelled.load(Ordering::Acquire)));
        cancelled.store(false, Ordering::Release);
        assert!(wait_between_stripes(0, || cancelled.load(Ordering::Acquire)));
    }
    use composition_node_api::{ChannelContract, Raster, ViewerSink};

    struct Preview(Mutex<Vec<(NodeId, Region, Vec<Pixel>)>>);
    impl ViewerSink for Preview {
        fn present(&self, node: NodeId, request: RenderRequest, raster: &Raster) -> Result<(), String> {
            self.0.lock().unwrap().push((node, request.region, pixels_for_region(raster, request.region)?));
            Ok(())
        }
    }

    struct Writer(Mutex<Vec<(NodeId, Region, usize)>>);
    impl ExternalSink for Writer {
        fn write(&self, node: NodeId, request: RenderRequest, packet: &Packet) -> Result<(), String> {
            let raster = packet.raster(RASTER_CHANNEL)?;
            self.0.lock().unwrap().push((node, request.region, raster.pixels.len()));
            Ok(())
        }
    }

    fn setup() -> (PacketExecutor, NodeId, NodeId, NodeId, Arc<PreparedGraph>) {
        let mut graph = Graph::new();
        let reader = graph.add(NodeOp::Read { filename: "source".into(), first_frame: 1, last_frame: 3, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        let mut target_format = RasterFormat::rgba32f(Some([4, 5]));
        target_format.sample_format = SampleFormat::Unsigned16;
        target_format.alpha_mode = AlphaMode::Straight;
        let writer = graph.add(NodeOp::Write { filename: "output.png".into(), first_frame: 1, last_frame: 3, frame_increment: 2, format: Some(target_format), force_resolution: true, roi_rows: 2, delay: 0 , border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Write").unwrap();
        graph.connect(reader, viewer, 0).unwrap();
        graph.connect(reader, writer, 0).unwrap();
        let mut settings = RenderSettings::for_output(viewer, 4, 5);
        settings.last_frame = 3;
        settings.stripe_rows = 2;
        let prepared = Arc::new(PreparedGraph::new(graph, settings).unwrap());
        let source_frame = Arc::new(Frame { width: 4, height: 5, pixels: vec![Pixel::from_straight([0.3, 0.5, 0.7, 1.0]); 20] });
        let mut sources = super::super::FrameSources::default();
        sources.insert(reader, source_frame);
        let input = Arc::new(RegionSourceAdapter { source: Arc::new(sources) });
        let executor = PacketExecutor::with_context(Arc::clone(&prepared), input, ExecutionContext::DiskExport).unwrap();
        (executor, reader, viewer, writer, prepared)
    }

    struct ContextProbeKernel;

    impl NodeKernel for ContextProbeKernel {
        fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
            BasicKernel.output_descriptions(node)
        }

        fn evaluate(&self, _node: &Node, _output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
            let context = upstream.context_node(request)?;
            let amount = context.get("amount").and_then(|value| value.as_f64()).ok_or("missing Context.amount")?;
            let pixel = Pixel::from_straight([amount as f32, context.time() as f32, context.frame() as f32 / 100.0, 1.0]);
            let mut packet = Packet::new();
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, vec![pixel; request.region.width as usize * request.region.height as usize])?))?;
            Ok(packet)
        }
    }

    #[test]
    fn kernel_reads_immutable_host_context_without_cross_execution_cache() {
        let mut graph = Graph::new();
        let node = graph.add(NodeOp::Background { rgba: [0.0, 0.0, 0.0, 1.0], width: 2, height: 2 }, "Probe").unwrap();
        let prepared = PreparedGraph::new(graph, RenderSettings::for_output(node, 2, 2)).unwrap();
        let mut registry = NodeRegistry::builtin();
        registry.register("background", Arc::new(ContextProbeKernel));
        let registry = Arc::new(registry);
        let region = Region { x: 0, y: 0, width: 2, height: 2 };
        let first = ContextNode::from_json(5, 0.125, &serde_json::json!({"amount": 0.25})).unwrap();
        let second = ContextNode::from_json(8, 0.5, &serde_json::json!({"amount": 0.75})).unwrap();
        let left = PacketExecutor::with_registry(Arc::new(prepared.clone().with_context_node(first)), Arc::new(composition_node_api::EmptySource), registry.clone()).unwrap();
        let right = PacketExecutor::with_registry(Arc::new(prepared.clone().with_context_node(second)), Arc::new(composition_node_api::EmptySource), registry).unwrap();
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| left.render_raster_frame(node, 0, 1, region, false).unwrap().0);
            let b = scope.spawn(|| right.render_raster_frame(node, 0, 1, region, false).unwrap().0);
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_eq!(a[0].rgba, [0.25, 0.125, 0.05, 1.0]);
        assert_eq!(b[0].rgba, [0.75, 0.5, 0.08, 1.0]);
        assert_eq!(prepared.context_node().unwrap().get("amount"), None);
    }

    #[test]
    fn frame_context_selects_frame_without_modifying_prepared_graph() {
        let (executor, reader, viewer, _writer, prepared) = setup();
        let region = Region { x: 0, y: 0, width: 2, height: 2 };
        let first = EvaluationContext::at_frame(1);
        let third = EvaluationContext::at_frame(3);
        assert!(executor.request_with_context(reader, 0, first, region).is_ok());
        assert!(executor.request_with_context(reader, 0, third, region).is_ok());
        let preview = Preview(Mutex::new(Vec::new()));
        executor.view_region_with_context(viewer, third, region, &preview).unwrap();
        assert_eq!(executor.cache_stats().entries, 2);
        assert_eq!(prepared.render.frame, 1);
    }

    #[test]
    fn drawing_outputs_carry_raster_and_structured_channels_together() {
        let mut graph = Graph::new();
        let curve = graph.add(NodeOp::poly_curve_default(), "Curve").unwrap();
        let ramp = graph.add(NodeOp::ramp_default(), "Ramp").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(curve, viewer, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(viewer, 32, 32)).unwrap());
        let executor = PacketExecutor::new(Arc::clone(&prepared), Arc::new(RegionSourceAdapter { source: Arc::new(super::super::FrameSources::default()) })).unwrap();
        let roi = Region { x:0,y:0,width:1,height:1 };
        let curve_packet = executor.request_frame(curve, 0, prepared.render.frame, roi).unwrap();
        let ramp_packet = executor.request_data_frame(ramp, 0, prepared.render.frame).unwrap();
        assert!(matches!(curve_packet.channel("curve"), Some(Channel::Curve(data)) if data.vertices.len() == 4 && data.closed && data.mode == composition_core::CurveMode::Nurbs));
        assert!(matches!(ramp_packet.channel("ramp"), Some(Channel::Ramp(data)) if data.mode == composition_core::RampMode::Linear));
        assert!(curve_packet.raster(RASTER_CHANNEL).is_err() && ramp_packet.raster(RASTER_CHANNEL).is_ok());
        assert!(executor.native_raster_size(curve, 0).is_err());
        assert!(!executor.output_descriptions(curve).unwrap()[0].channels.iter().any(|channel| channel.name == RASTER_CHANNEL));
        assert!(curve_packet.dirty().is_some() && ramp_packet.dirty().is_some());
        assert!(executor.output_descriptions(curve).unwrap()[0].channels.iter().any(|channel| channel.contract == ChannelContract::Curve));
        assert!(executor.output_descriptions(ramp).unwrap()[0].channels.iter().any(|channel| channel.contract == ChannelContract::Ramp));
    }

    fn transparent_raster_input(graph: &mut Graph, target: NodeId, width: u32, height: u32) {
        let background = graph.add(NodeOp::Background { rgba: [0.0; 4], width, height }, "Transparent raster").unwrap();
        graph.connect(background, target, 0).unwrap();
    }

    #[test]
    fn data_only_polycurve_preserves_named_point_without_raster() {
        let mut graph = Graph::new();
        let point = graph.add(NodeOp::Point { points: vec![composition_core::NamedPoint { name: "origin".into(), position: [14.0, 9.0], rgba: [0.25, 0.5, 0.75, 1.0] }] }, "Point").unwrap();
        let curve = graph.add(NodeOp::poly_curve_default(), "Geometry").unwrap();
        graph.connect(point, curve, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(curve, 32, 32)).unwrap());
        let executor = PacketExecutor::new(prepared, Arc::new(RegionSourceAdapter { source: Arc::new(super::super::FrameSources::default()) })).unwrap();
        let packet = executor.request_frame(curve, 0, 1, Region { x: 0, y: 0, width: 32, height: 32 }).unwrap();
        assert!(matches!(packet.channel("origin"), Some(Channel::PointRgba { position, .. }) if *position == [14.0, 9.0]));
        assert!(packet.channel("curve").is_some());
        assert!(packet.raster(RASTER_CHANNEL).is_err());
        assert!(executor.native_raster_size(curve, 0).is_err());
        let channels = &executor.output_descriptions(curve).unwrap()[0].channels;
        assert!(!channels.iter().any(|channel| channel.name == RASTER_CHANNEL));
        assert!(channels.iter().any(|channel| channel.name == "origin"));
    }

    #[test]
    fn diagonal_square_cap_survives_crop_and_roi() {
        use composition_core::{CurveMode, PolyVertex, StrokeCap, StrokeJoin};
        for (mode, colored) in [(CurveMode::Polygon, false), (CurveMode::Nurbs, false), (CurveMode::Nurbs, true)] {
            let mut graph = Graph::new();
            let mut op = NodeOp::poly_curve_default();
            let NodeOp::PolyCurve { curve, options, fill_enabled, stroke_width, join, cap, .. } = &mut op else { unreachable!() };
            options.width = 96;
            options.height = 96;
            options.apply = false;
            curve.vertices = [[32.0, 32.0], [64.0, 64.0]].into_iter().map(PolyVertex::new).collect();
            curve.mode = mode;
            curve.closed = false;
            curve.colored = colored.then(composition_core::ColorStroke::default);
            *fill_enabled = false;
            *stroke_width = 20.0;
            *join = StrokeJoin::Bevel;
            *cap = StrokeCap::Square;
            let node = graph.add(op, "Square cap").unwrap();
            transparent_raster_input(&mut graph, node, 96, 96);
            let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(node, 96, 96)).unwrap());
            let executor = PacketExecutor::new(prepared, Arc::new(RegionSourceAdapter { source: Arc::new(super::super::FrameSources::default()) })).unwrap();
            let full = executor.request_native_frame(node, 0, 1, Region { x: 0, y: 0, width: 96, height: 96 }).unwrap();
            let sub = executor.request_native_frame(node, 0, 1, Region { x: 19, y: 32, width: 1, height: 1 }).unwrap();
            let bounds = full.raster_info().unwrap().crop_bounds.unwrap_or_else(|| panic!("expected non-full crop for {mode:?}, colored={colored}"));
            assert!(bounds[0] <= 17 && bounds[1] <= 17 && bounds[2] >= 79 && bounds[3] >= 79);
            assert_eq!(sub.raster_info().unwrap().crop_bounds, Some(bounds));
            let pixel = full.raster(RASTER_CHANNEL).unwrap().pixels[32 * 96 + 19];
            assert!(pixel.rgba[3] > 0.5);
            assert!((sub.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba[3] - pixel.rgba[3]).abs() <= 0.02);
        }
    }

    fn square_curve(graph: &mut Graph, name: &str, left: f32, top: f32, right: f32, bottom: f32, color: [f32;4]) -> NodeId {
        let mut op = NodeOp::poly_curve_default();
        let NodeOp::PolyCurve { curve, fill, stroke_enabled, options, .. } = &mut op else { unreachable!() };
        *curve = composition_core::PolyData::polygon([[left,top],[right,top],[right,bottom],[left,bottom]], true);
        curve.name = name.into();
        *fill = color;
        *stroke_enabled = false;
        options.width = 40;
        options.height = 40;
        graph.add(op, name).unwrap()
    }

    struct NoRasterAccess;
    impl ExternalSource for NoRasterAccess {
        fn read(&self, _node: NodeId, _request: RenderRequest) -> Result<Option<Packet>, String> { panic!("geometry output requested source raster") }
        fn describe_raster(&self, _node: NodeId) -> Result<Option<RasterFormat>, String> { panic!("geometry output requested source raster description") }
    }

    #[test]
    fn polycurve_geometry_output_does_not_pull_raster_and_is_roi_independent() {
        let mut graph = Graph::new();
        let image = graph.add(NodeOp::ImageInput,"Unavailable raster").unwrap();
        let source = square_curve(&mut graph,"Source",4.0,4.0,36.0,36.0,[1.0,0.0,0.0,1.0]);
        graph.connect(image, source, 0).unwrap();
        let mut op = NodeOp::poly_curve_default();
        let NodeOp::PolyCurve { curve_source, fill, options, .. } = &mut op else { unreachable!() };
        *curve_source = composition_core::CurveSource::Input;
        *fill = [0.0,1.0,0.0,0.5];
        options.width = 40; options.height = 40;
        let live = graph.add(op,"Live").unwrap();
        graph.connect(source, live, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph,RenderSettings::for_output(live,40,40)).unwrap());
        let executor = PacketExecutor::new(prepared,Arc::new(NoRasterAccess)).unwrap();
        let a = executor.request_data_frame(live,1,1).unwrap();
        let b = executor.request_frame(live,1,1,Region { x:12,y:12,width:8,height:8 }).unwrap();
        assert!(a.raster(RASTER_CHANNEL).is_err());
        assert!(matches!(a.channel("curve"),Some(Channel::Curve(c)) if c.name == "Source" && c.fill_rgba == Some([0.0,1.0,0.0,0.5])));
        assert!(Arc::ptr_eq(&a,&b));
    }

    #[test]
    fn two_contour_region_feathers_and_matches_tile() {
        let mut graph = Graph::new();
        let outer = square_curve(&mut graph,"Outer",4.0,4.0,36.0,36.0,[1.0;4]);
        let inner = square_curve(&mut graph,"Inner",12.0,12.0,28.0,28.0,[1.0;4]);
        let mut op = NodeOp::curve_region_default();
        let NodeOp::CurveRegion { rgba, options, .. } = &mut op else { unreachable!() };
        *rgba = [1.0,0.0,0.0,1.0];
        options.width = 40; options.height = 40;
        let region = graph.add(op,"Region").unwrap();
        graph.connect_output(outer,1,region,0).unwrap(); graph.connect_output(inner,1,region,1).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph,RenderSettings::for_output(region,40,40)).unwrap());
        let executor = PacketExecutor::new(prepared,Arc::new(NoRasterAccess)).unwrap();
        let full = executor.request_native_frame(region,0,1,Region { x:0,y:0,width:40,height:40 }).unwrap();
        let raster = full.raster(RASTER_CHANNEL).unwrap();
        assert_eq!(raster.pixels[20*40+20].rgba,[1.0,0.0,0.0,1.0]);
        assert_eq!(raster.pixels[1*40+1].rgba,[0.0;4]);
        let alpha = raster.pixels[20*40+8].rgba[3];
        assert!(alpha > 0.3 && alpha < 0.8);
        let tile = executor.request_native_frame(region,0,1,Region { x:8,y:20,width:1,height:1 }).unwrap();
        assert_eq!(tile.raster(RASTER_CHANNEL).unwrap().pixels[0],raster.pixels[20*40+8]);
    }

    #[test]
    fn sdf_meta_keeps_fill_colors_and_independent_curve_array() {
        let mut graph = Graph::new();
        let red = square_curve(&mut graph,"Red",4.0,4.0,12.0,16.0,[1.0,0.0,0.0,1.0]);
        let blue = square_curve(&mut graph,"Blue",24.0,4.0,32.0,16.0,[0.0,0.0,1.0,1.0]);
        let mut op = NodeOp::sdf_meta_default();
        let NodeOp::SdfMeta { radius, options, .. } = &mut op else { unreachable!() };
        *radius = 6.0; options.width = 40; options.height = 40;
        let sdf = graph.add(op.clone(),"Meta").unwrap();
        graph.connect(red,sdf,0).unwrap(); graph.connect_output(blue,1,sdf,1).unwrap();
        let NodeOp::SdfMeta { inputs, weights, .. } = &mut op else { unreachable!() };
        *inputs = 3; weights.push(1.0);
        graph.set_op(sdf,op).unwrap();
        assert_eq!(graph.node(sdf).unwrap().inputs,vec![Some(red),Some(blue),None]);
        assert_eq!(graph.node(sdf).unwrap().input_outputs,vec![0,1,0]);
        let mut nested = NodeOp::sdf_meta_default();
        let NodeOp::SdfMeta { inputs, weights, options, .. } = &mut nested else { unreachable!() };
        *inputs = 1; weights.truncate(1); options.width = 40; options.height = 40;
        let nested = graph.add(nested,"Nested Meta").unwrap();
        graph.connect_output(sdf,1,nested,0).unwrap();
        let graph: Graph = serde_json::from_value(serde_json::to_value(graph).unwrap()).unwrap();
        assert_eq!(graph.node(nested).unwrap().input_outputs,vec![1]);
        let prepared = Arc::new(PreparedGraph::new(graph,RenderSettings::for_output(sdf,40,40)).unwrap());
        let executor = PacketExecutor::new(prepared,Arc::new(NoRasterAccess)).unwrap();
        let data = executor.request_data_frame(nested,1,1).unwrap();
        assert!(data.raster(RASTER_CHANNEL).is_err());
        assert!(matches!(data.channel("curves"),Some(Channel::Curves(curves)) if curves.len()==2 && curves[0].fill_rgba==Some([1.0,0.0,0.0,1.0]) && curves[1].fill_rgba==Some([0.0,0.0,1.0,1.0])));
        let full = executor.request_native_frame(sdf,0,1,Region { x:0,y:0,width:40,height:40 }).unwrap();
        assert!(full.channel("curves").is_none());
        let raster = full.raster(RASTER_CHANNEL).unwrap();
        assert!(raster.pixels[8*40+8].rgba[0] > 0.9 && raster.pixels[8*40+28].rgba[2] > 0.9);
        assert_eq!(raster.pixels[35*40+35].rgba,[0.0;4]);
        let tile = executor.request_native_frame(sdf,0,1,Region { x:8,y:8,width:1,height:1 }).unwrap();
        assert_eq!(tile.raster(RASTER_CHANNEL).unwrap().pixels[0],raster.pixels[8*40+8]);
    }

    #[test]
    fn nurbs_packet_respects_roi_and_preserves_control_data() {
        use composition_core::{CurveMode, PolyVertex};
        let mut graph = Graph::new();
        let mut op = NodeOp::poly_curve_default();
        let NodeOp::PolyCurve { curve, options, fill, stroke_width, .. } = &mut op else { unreachable!() };
        options.width = 40;
        options.height = 40;
        options.apply = false;
        curve.vertices = [[8.0, 8.0], [32.0, 8.0], [32.0, 32.0], [8.0, 32.0]].into_iter().map(PolyVertex::new).collect();
        curve.vertices[1].weight = 2.0;
        curve.vertices[1].corner = true;
        *fill = [0.25, 0.5, 1.0, 1.0];
        *stroke_width = 0.0;
        let mut expected = curve.clone();
        expected.fill_rgba = Some(*fill);
        let node = graph.add(op, "NURBS").unwrap();
        transparent_raster_input(&mut graph, node, 40, 40);
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(node, 40, 40)).unwrap());
        let executor = PacketExecutor::new(prepared, Arc::new(RegionSourceAdapter { source: Arc::new(super::super::FrameSources::default()) })).unwrap();
        let full = executor.request_native_frame(node, 0, 1, Region { x: 0, y: 0, width: 40, height: 40 }).unwrap();
        let tile = executor.request_native_frame(node, 0, 1, Region { x: 12, y: 12, width: 16, height: 16 }).unwrap();
        assert!(matches!(tile.channel("curve"), Some(Channel::Curve(data)) if data.mode == CurveMode::Nurbs && data.as_ref() == &expected));
        assert_eq!(full.raster_info().unwrap().crop_bounds, Some([7, 7, 33, 33]));
        assert_eq!(tile.raster_info().unwrap().crop_bounds, full.raster_info().unwrap().crop_bounds);
        let full_pixels = &full.raster(RASTER_CHANNEL).unwrap().pixels;
        let tile_pixels = &tile.raster(RASTER_CHANNEL).unwrap().pixels;
        assert!(full_pixels.iter().any(|p| p.rgba[3] > 0.5));
        for y in 0..16 { for x in 0..16 { for c in 0..4 { assert!((tile_pixels[y * 16 + x].rgba[c] - full_pixels[(y + 12) * 40 + x + 12].rgba[c]).abs() <= 0.02); } } }
    }

    #[test]
    fn imported_polycurve_affine_matches_raster_geometry_and_input() {
        use composition_core::{CurveSource, PolyData};
        use craft_nurbs::{CurveFile, color::{Color, Paint}, geom::Affine, model::{Appearance, Curve, StrokeStyle}};
        let local = PolyData::polygon([[0.0, 0.0], [10.0, 0.0], [10.0, 20.0], [0.0, 20.0]], true);
        let xf = Affine::new([0.0, 2.0, -1.5, 0.0, 80.0, 20.0]);
        let original = CurveFile::new(Curve { path: local.native_path([1.0; 4]).unwrap(), xf, appearance: Appearance { fill: Paint::solid(Color::WHITE), stroke: StrokeStyle::new(Paint::None, 0.0) }, colored: None, opacity: 1.0, visible: true });
        let (proxy, file) = composition_core::parse_polycurve_bundle_json(&original.to_json().unwrap()).unwrap();
        assert_eq!(proxy.vertices[0].point, [0.0, 0.0]);
        assert_eq!(file, original);
        let matrix = composition_core::polycurve_root_matrix(Some(&file));
        let inverse = composition_core::matrix_inverse(matrix).unwrap();
        for point in proxy.control_points() {
            let canvas = composition_core::matrix_point(matrix,point).unwrap();
            let local = composition_core::matrix_point(inverse,canvas).unwrap();
            assert!((local[0]-point[0]).abs()<1e-5 && (local[1]-point[1]).abs()<1e-5);
        }
        assert_eq!(composition_core::matrix_point(matrix,[10.0,20.0]),Some([50.0,40.0]));
        let canvas_proxy = composition_core::polycurve_canvas_proxy(&proxy, Some(&file), [1.0; 4]).unwrap();
        assert_eq!(canvas_proxy.control_points(), vec![[80.0, 20.0], [80.0, 40.0], [50.0, 40.0], [50.0, 20.0]]);
        let canvas_path = canvas_proxy.native_path([1.0; 4]).unwrap();
        let root = file.curve(file.root).unwrap();
        for u in [0.0, 0.125, 0.37, 0.75, 1.0] {
            let expected = xf * root.path.evaluate(u).unwrap();
            let actual = canvas_path.evaluate(u).unwrap();
            assert!((expected.x - actual.x).abs() < 1e-8 && (expected.y - actual.y).abs() < 1e-8);
        }
        let saved = composition_core::encode_polycurve_bundle_json(&proxy, Some(&file), [1.0; 4], 0.0).unwrap();
        assert_eq!(CurveFile::from_json(&saved).unwrap(), original);

        let mut graph = Graph::new();
        let mut source_op = NodeOp::poly_curve_default();
        let NodeOp::PolyCurve { curve, primary_file, fill, stroke_enabled, options, .. } = &mut source_op else { unreachable!() };
        *curve = proxy.clone();
        *primary_file = Some(file.clone());
        *fill = [1.0; 4];
        *stroke_enabled = false;
        options.width = 128;
        options.height = 96;
        options.use_crop = false;
        let source = graph.add(source_op, "Imported JSON").unwrap();
        transparent_raster_input(&mut graph, source, 128, 96);
        let mut input_op = NodeOp::poly_curve_default();
        let NodeOp::PolyCurve { curve, curve_source, primary_file, stroke_enabled, options, .. } = &mut input_op else { unreachable!() };
        *curve = proxy;
        *curve_source = CurveSource::Input;
        *primary_file = Some(file);
        *stroke_enabled = false;
        options.width = 128;
        options.height = 96;
        options.use_crop = false;
        let input = graph.add(input_op, "Input rerasterize").unwrap();
        graph.connect(source, input, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(input, 128, 96)).unwrap());
        let executor = PacketExecutor::new(prepared, Arc::new(RegionSourceAdapter { source: Arc::new(super::super::FrameSources::default()) })).unwrap();
        let roi = Region { x: 0, y: 0, width: 128, height: 96 };
        for node in [source, input] {
            let geometry = executor.request_data_frame(node, 1, 1).unwrap();
            assert!(matches!(geometry.channel("curve"), Some(Channel::Curve(data)) if data.control_points() == canvas_proxy.control_points()));
            let raster = executor.request_native_frame(node, 0, 1, roi).unwrap();
            assert!(matches!(raster.channel("curve"), Some(Channel::Curve(data)) if data.control_points() == canvas_proxy.control_points()));
            let pixels = &raster.raster(RASTER_CHANNEL).unwrap().pixels;
            assert!(pixels[30 * 128 + 65].rgba[3] > 0.95);
            assert_eq!(pixels[10 * 128 + 5].rgba[3], 0.0);
        }
        let tile = executor.request_native_frame(source, 0, 1, Region { x: 60, y: 25, width: 8, height: 8 }).unwrap();
        assert!(tile.raster(RASTER_CHANNEL).unwrap().pixels.iter().all(|p| p.rgba[3] > 0.95));
    }

    #[test]
    fn pan_and_input_polycurve_preserve_named_geometry_and_splines() {
        use composition_core::{ColorStroke, CurveSource, PolyData};
        let mut graph = Graph::new();
        let mut source = NodeOp::poly_curve_default();
        let NodeOp::PolyCurve { curve, fill_enabled, stroke_enabled, options, .. } = &mut source else { unreachable!() };
        *curve = PolyData::polygon([[4.0,4.0],[10.0,4.0],[10.0,10.0]],true);
        curve.name = "source geometry".into();
        curve.colored = Some(ColorStroke::default());
        *fill_enabled = false;
        *stroke_enabled = false;
        options.width = 48;
        options.height = 48;
        let source = graph.add(source,"Source").unwrap();
        transparent_raster_input(&mut graph, source, 48, 48);
        let pan = graph.add(NodeOp::Pan { zoom_origin: [0.0,0.0], zoom: 1.0, zoom_neutral: 0.0, move_by: [3.0,5.0], targets: composition_core::TransformTargets::default() }, "Pan").unwrap();
        graph.connect(source,pan,0).unwrap();
        let mut render = NodeOp::poly_curve_default();
        let NodeOp::PolyCurve { curve_source, options, stroke_enabled, .. } = &mut render else { unreachable!() };
        *curve_source = CurveSource::Input;
        *stroke_enabled = false;
        options.use_crop = false;
        let render = graph.add(render,"Rasterize").unwrap();
        graph.connect(pan,render,0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(render,48,48)).unwrap());
        let executor = PacketExecutor::new(prepared,Arc::new(RegionSourceAdapter { source: Arc::new(super::super::FrameSources::default()) })).unwrap();
        let data = executor.request_data_frame(pan,0,1).unwrap();
        assert!(matches!(data.channel("curve"),Some(Channel::Curve(c)) if c.name == "source geometry" && c.vertices[0].point == [4.0,4.0]));
        assert_eq!(data.channel_transform("curve").unwrap()[0][2],3.0);
        assert!(matches!(data.channel("spline.opacity"),Some(Channel::Spline(_))));
        let packet = executor.request_native_frame(render,0,1,Region { x:0,y:0,width:48,height:48 }).unwrap();
        assert!(matches!(packet.channel("curve"),Some(Channel::Curve(c)) if c.name == "source geometry" && c.vertices[0].point == [4.0,4.0]));
        assert!(matches!(packet.channel("spline.width"),Some(Channel::Spline(_))));
        assert!(executor.output_descriptions(render).unwrap()[0].channels.iter().any(|channel| channel.contract == ChannelContract::Spline));
        assert!(packet.raster(RASTER_CHANNEL).unwrap().pixels.iter().any(|pixel| pixel.rgba[3] > 0.5));
        assert!(executor.request_native_frame(source,0,1,Region { x:0,y:0,width:48,height:48 }).unwrap().raster(RASTER_CHANNEL).unwrap().pixels.iter().all(|pixel| pixel.rgba == [0.0;4]));
    }

    #[test]
    fn apply_ramp_preserves_curve_in_the_same_packet() {
        let mut graph = Graph::new();
        let curve = graph.add(NodeOp::poly_curve_default(), "Curve").unwrap();
        let mut ramp_op = NodeOp::ramp_default();
        if let NodeOp::Ramp { options, .. } = &mut ramp_op { options.apply = true; }
        let ramp = graph.add(ramp_op, "Ramp").unwrap();
        graph.connect(curve, ramp, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(ramp,32,32)).unwrap());
        let executor = PacketExecutor::new(prepared, Arc::new(RegionSourceAdapter { source: Arc::new(super::super::FrameSources::default()) })).unwrap();
        let packet = executor.request_data_frame(ramp,0,1).unwrap();
        assert!(packet.raster(RASTER_CHANNEL).is_ok());
        assert!(matches!(packet.channel("curve"), Some(Channel::Curve(_))));
        assert!(matches!(packet.channel("ramp"), Some(Channel::Ramp(_))));
        let descriptions = executor.output_descriptions(ramp).unwrap();
        assert!(descriptions[0].channels.iter().any(|channel| channel.contract == ChannelContract::Curve));
        assert!(descriptions[0].channels.iter().any(|channel| channel.contract == ChannelContract::Ramp));
    }

    #[test]
    fn viewer_has_no_outputs_and_requests_raster_to_display() {
        let (executor, reader, viewer, _writer, prepared) = setup();
        assert!(prepared.graph.node(viewer).unwrap().outputs.is_empty());
        assert!(executor.output_descriptions(viewer).unwrap().is_empty());
        let roi = Region { x: 1, y: 2, width: 2, height: 2 };
        assert!(executor.request(viewer, 0, roi).unwrap_err().contains("no output"));
        let preview = Preview(Mutex::new(Vec::new()));
        executor.view_region_frame(viewer, 1, roi, &preview).unwrap();
        executor.view_region_frame(viewer, 1, roi, &preview).unwrap();
        let delivered = preview.0.lock().unwrap();
        assert_eq!(delivered.len(), 2);
        assert_eq!(delivered[0].0, viewer);
        assert_eq!(delivered[0].1, roi);
        assert_eq!(delivered[0].2.len(), 4);
        assert_eq!(delivered[0].2[0].straight(), [0.3, 0.5, 0.7, 1.0]);
        assert!(executor.cache_stats().hits >= 1);
        drop(delivered);
        assert_eq!(executor.view_pixels_frame(viewer, 1, roi).unwrap().len(), 4);
        let read_format = executor.output_descriptions(reader).unwrap();
        assert_eq!(read_format[0].name, "raster");
        assert!(matches!(&read_format[0].channels[0].contract, ChannelContract::Raster(format) if format.dimensions == Some([4, 5])));
        let full = render_prepared_pull(prepared, Arc::new(RegionSourceAdapter { source: Arc::new({
            let mut frames = super::super::FrameSources::default();
            frames.insert(reader, Arc::new(Frame { width: 4, height: 5, pixels: vec![Pixel::from_straight([0.3, 0.5, 0.7, 1.0]); 20] }));
            frames
        }) })).unwrap();
        assert_eq!(full.pixels.len(), 20);
    }

    #[test]
    fn invert_and_exposure_pull_only_requested_roi_and_preserve_alpha() {
        let mut graph = Graph::new();
        let read = graph.add(NodeOp::Read { filename: "memory".into(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let invert = graph.add(NodeOp::Invert, "Invert").unwrap();
        let exposure = graph.add(NodeOp::Exposure { stops: 1.0 }, "Exposure").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(read, invert, 0).unwrap();
        graph.connect(invert, exposure, 0).unwrap();
        graph.connect(exposure, viewer, 0).unwrap();
        let settings = RenderSettings::for_output(viewer, 2, 2);
        let prepared = Arc::new(PreparedGraph::new(graph, settings).unwrap());
        let mut frames = super::super::FrameSources::default();
        frames.insert(read, Arc::new(Frame { width: 2, height: 2, pixels: vec![Pixel::from_straight([0.2, 0.4, 0.6, 0.5]); 4] }));
        let source = Arc::new(RegionSourceAdapter { source: Arc::new(frames) });
        let executor = PacketExecutor::new(prepared, source).unwrap();
        let roi = Region { x: 1, y: 0, width: 1, height: 1 };
        let packet = executor.request_frame(exposure, 0, 1, roi).unwrap();
        let raster = packet.raster(RASTER_CHANNEL).unwrap();
        assert_eq!(raster.region, roi);
        assert_eq!(raster.pixels.len(), 1);
        let rgba = raster.pixels[0].rgba;
        for (actual, expected) in rgba.iter().zip([0.8, 0.6, 0.4, 0.5]) {
            assert!((*actual - expected).abs() < 0.00001);
        }
        assert!(packet.dirty().is_some());
        let metadata = packet.raster_info().expect("every evaluated raster output must provide raster info");
        assert_eq!(metadata.format.dimensions, Some([2, 2]));
        assert_eq!(metadata.format.pixel_aspect_ratio, Some(1.0));
        assert_eq!(metadata.channel_count, 4);
        let output = executor.output_descriptions(exposure).unwrap();
        assert!(output[0].channels.iter().any(|channel| channel.name == "raster info"));
        assert!(output[0].channels.iter().any(|value| value.name == DIRTY_CHANNEL));
        let subscription = executor.subscribe_viewer(viewer).unwrap();
        let revision = executor.mark_output_dirty(read, 0, Some(1), Some(roi)).unwrap();
        assert_eq!(subscription.try_recv().unwrap().revision, revision);
        let presented = executor.view_pixels_frame(viewer, 1, roi).unwrap();
        assert_eq!(presented.len(), 1);
    }

    #[test]
    fn dirty_channel_notifies_the_subscribed_viewer() {
        let (executor, reader, viewer, _writer, _prepared) = setup();
        let source_events = executor.subscribe_output(reader, 0).unwrap();
        let viewer_events = executor.subscribe_viewer(viewer).unwrap();
        let region = Region { x: 0, y: 0, width: 4, height: 2 };
        let revision = executor.mark_output_dirty(reader, 0, Some(1), Some(region)).unwrap();
        let source_event = source_events.try_recv().unwrap();
        let viewer_event = viewer_events.try_recv().unwrap();
        assert_eq!(source_event.output, Some(0));
        assert_eq!(viewer_event.output, None);
        assert_eq!(source_event.revision, revision);
        assert_eq!(viewer_event.timestamp_unix_ns, source_event.timestamp_unix_ns);
        assert!(source_event.timestamp_unix_ns > 0);
        let output = executor.request_frame(reader, 0, 1, region).unwrap();
        assert_eq!(output.dirty().unwrap().revision, revision);
    }

    #[test]
    fn writer_preview_is_black_until_a_stripe_is_rendered() {
        let (executor, _reader, _viewer, writer, _prepared) = setup();
        let first = Region { x: 0, y: 0, width: 4, height: 2 };
        let pending = Region { x: 0, y: 2, width: 4, height: 2 };
        let before = executor.rgba_region_frame(writer, 0, 1, first).unwrap();
        assert!(before.iter().all(|pixel| pixel.straight() == [0.0, 0.0, 0.0, 1.0]));
        let events = executor.subscribe_output(writer, 0).unwrap();
        let sink = Writer(Mutex::new(Vec::new()));
        assert!(executor.write_region_frame(writer, 1, first, &sink).unwrap());
        let event = events.try_recv().unwrap();
        assert_eq!(event.region, Some(first));
        assert!(event.timestamp_unix_ns > 0);
        let calculated = executor.rgba_region_frame(writer, 0, 1, first).unwrap();
        assert_eq!(calculated[0].straight(), [0.3, 0.5, 0.7, 1.0]);
        let not_calculated = executor.rgba_region_frame(writer, 0, 1, pending).unwrap();
        assert!(not_calculated.iter().all(|pixel| pixel.straight() == [0.0, 0.0, 0.0, 1.0]));
    }

    #[test]
    fn preview_writer_computes_stripes_notifies_viewer_and_does_not_write_to_sink() {
        let (disk_executor, _reader, viewer, writer, original) = setup();
        let mut graph = original.graph.clone();
        graph.connect(writer, viewer, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, original.render.clone()).unwrap());
        let source = Arc::clone(&disk_executor.source);
        let executor = PacketExecutor::with_context(prepared, source, ExecutionContext::Preview).unwrap();
        assert!(!executor.has_writer_preview_data(writer, 1));
        let notifications = executor.subscribe_viewer(viewer).unwrap();
        let initial = Region { x: 0, y: 0, width: 4, height: 2 };
        let bottom = Region { x: 0, y: 2, width: 4, height: 2 };
        assert_eq!(executor.view_pixels_frame(viewer, 1, initial).unwrap()[0].straight(), [0.0, 0.0, 0.0, 1.0]);
        assert!(executor.preview_write_region_frame(writer, 1, initial).unwrap());
        assert!(executor.has_writer_preview_data(writer, 1));
        assert!(!executor.has_writer_preview_data(writer, 2));
        let event = notifications.try_recv().unwrap();
        assert_eq!(event.region, None);
        assert_eq!(event.frame, Some(1));
        assert!(event.timestamp_unix_ns > 0);
        assert_eq!(executor.view_pixels_frame(viewer, 1, initial).unwrap()[0].straight(), [0.3, 0.5, 0.7, 1.0]);
        assert_eq!(executor.view_pixels_frame(viewer, 1, bottom).unwrap()[0].straight(), [0.0, 0.0, 0.0, 1.0]);
        let cancelled = AtomicBool::new(false);
        assert_eq!(executor.preview_write_frame_at(writer, 1, &cancelled).unwrap(), 3);
        assert_eq!(executor.view_pixels_frame(viewer, 1, bottom).unwrap()[0].straight(), [0.3, 0.5, 0.7, 1.0]);
        assert!(executor.write_frame_at(writer, 1, &Writer(Mutex::new(Vec::new()))).is_err());
    }

    #[test]
    fn downstream_dirty_does_not_evict_full_frame_ofx_cache() {
        let mut graph = Graph::new();
        let source = graph.add(NodeOp::ImageInput, "Input").unwrap();
        let effect = graph.add(NodeOp::Ofx { plugin_identifier: "unloaded".into(), plugin_path: "unloaded.ofx".into(), inputs: 1, input_names: Vec::new(), parameter_layout: Vec::new(), parameters: Default::default(), controls_description: String::new() }, "OFX").unwrap();
        let output = graph.add(NodeOp::Output, "Output").unwrap();
        graph.connect(source, effect, 0).unwrap();
        graph.connect(effect, output, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(output, 2, 2)).unwrap());
        let executor = PacketExecutor::new(prepared, Arc::new(RegionSourceAdapter { source: Arc::new(super::super::FrameSources::default()) })).unwrap();
        let previous = executor.source_generation.load(Ordering::Acquire);
        executor.mark_output_dirty(output, 0, None, None).unwrap();
        assert_eq!(executor.source_generation.load(Ordering::Acquire), previous);
        executor.mark_output_dirty(source, 0, None, None).unwrap();
        assert!(executor.source_generation.load(Ordering::Acquire) > previous);
    }

    #[test]
    fn write_declares_requested_raster_and_streams_selected_frames() {
        let (executor, _reader, _viewer, writer, _prepared) = setup();
        let outputs = executor.output_descriptions(writer).unwrap();
        assert_eq!(outputs.len(), 1);
        assert!(outputs[0].channels.iter().any(|channel| channel.name == "raster info"));
        assert!(outputs[0].channels.iter().any(|channel| channel.name == DIRTY_CHANNEL && channel.contract == ChannelContract::Dirty));
        assert!(matches!(&outputs[0].channels[0].contract, ChannelContract::Raster(format) if format.sample_format == SampleFormat::Unsigned16 && format.dimensions == Some([4, 5])));
        let sink = Writer(Mutex::new(Vec::new()));
        assert_eq!(executor.write_frame_at(writer, 1, &sink).unwrap(), 3);
        assert_eq!(executor.write_frame_at(writer, 2, &sink).unwrap(), 0);
        assert_eq!(executor.write_frame_at(writer, 3, &sink).unwrap(), 3);
        let rows = sink.0.lock().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].1, Region { x: 0, y: 0, width: 4, height: 2 });
        assert_eq!(rows[1].1, Region { x: 0, y: 2, width: 4, height: 2 });
        assert_eq!(rows[2].1, Region { x: 0, y: 4, width: 4, height: 1 });
        assert_eq!(rows[2].2, 4);
    }
}

#[cfg(test)]
mod container_render_tests {
    use super::*;
    use composition_core::{new_container_operation, BoundaryMode, Frame, Pixel};

    #[test]
    fn pass_through_container_preserves_alpha_and_partial_region() {
        let mut graph = Graph::new();
        let reader = graph.add(NodeOp::Read { filename: "memory".into(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let container = graph.add(new_container_operation(), "Container").unwrap();
        graph.connect(reader, container, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(container, 3, 2)).unwrap());
        let mut sources = super::super::FrameSources::default();
        let input = vec![Pixel { rgba: [0.0, 0.0, 0.0, 0.0] }, Pixel { rgba: [0.2, 0.3, 0.4, 0.5] }, Pixel { rgba: [0.8, 0.6, 0.2, 1.0] }, Pixel { rgba: [0.0; 4] }, Pixel { rgba: [0.1, 0.2, 0.3, 1.0] }, Pixel { rgba: [0.0; 4] }];
        sources.insert(reader, Arc::new(Frame { width: 3, height: 2, pixels: input.clone() }));
        let executor = PacketExecutor::new(prepared, Arc::new(super::super::RegionSourceAdapter { source: Arc::new(sources) })).unwrap();
        let region = Region { x: 1, y: 0, width: 2, height: 2 };
        let result = executor.rgba_region_frame(container, 0, 1, region).unwrap();
        assert_eq!(result.iter().map(|p| p.rgba).collect::<Vec<_>>(), vec![input[1].rgba, input[2].rgba, input[4].rgba, input[5].rgba]);
    }

    #[test]
    fn nested_container_evaluates_internal_invert() {
        let mut graph = Graph::new();
        let reader = graph.add(NodeOp::Read { filename: "memory".into(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let outer = graph.add(new_container_operation(), "Outer").unwrap();
        graph.connect(reader, outer, 0).unwrap();
        let mut inside = graph.scoped(&[outer]).unwrap();
        let nested = inside.add(new_container_operation(), "Inner").unwrap();
        let input = inside.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerInput { .. })).unwrap().id;
        let output = inside.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerOutput { .. })).unwrap().id;
        inside.connect(input, nested, 0).unwrap();
        inside.connect(nested, output, 0).unwrap();
        graph.update_container(&[outer], inside).unwrap();
        let mut deepest = graph.scoped(&[outer, nested]).unwrap();
        let input = deepest.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerInput { .. })).unwrap().id;
        let output = deepest.nodes().iter().find(|node| matches!(node.op, NodeOp::ContainerOutput { .. })).unwrap().id;
        let invert = deepest.add(NodeOp::Invert, "Invert").unwrap();
        deepest.connect(input, invert, 0).unwrap();
        deepest.connect(invert, output, 0).unwrap();
        graph.update_container(&[outer, nested], deepest).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(outer, 1, 1)).unwrap());
        let mut sources = super::super::FrameSources::default();
        sources.insert(reader, Arc::new(Frame { width: 1, height: 1, pixels: vec![Pixel { rgba: [0.1, 0.2, 0.3, 0.5] }] }));
        let executor = PacketExecutor::new(prepared, Arc::new(super::super::RegionSourceAdapter { source: Arc::new(sources) })).unwrap();
        let output = executor.rgba_region_frame(outer, 0, 1, Region { x: 0, y: 0, width: 1, height: 1 }).unwrap();
        for (actual, expected) in output[0].rgba.iter().zip([0.4, 0.3, 0.2, 0.5]) { assert!((actual - expected).abs() < 0.000001); }
    }
}

#[cfg(test)]
mod temporal_contract_tests {
    use super::*;
    use composition_core::{Graph, NodeOp, PreparedGraph, RenderSettings};

    fn executor(graph: Graph, output: NodeId) -> PacketExecutor {
        let mut render = RenderSettings::for_output(output, 3, 2);
        render.first_frame = 1;
        render.last_frame = 8;
        let prepared = Arc::new(PreparedGraph::new(graph, render).unwrap());
        PacketExecutor::new(prepared, Arc::new(composition_node_api::EmptySource)).unwrap()
    }

    fn scene(max_frames: usize) -> (Graph, NodeId, NodeId, NodeId) {
        let mut graph = Graph::new();
        let red = graph.add(NodeOp::Background { rgba: [1.0, 0.0, 0.0, 1.0], width: 3, height: 2 }, "Red").unwrap();
        let green = graph.add(NodeOp::Background { rgba: [0.0, 1.0, 0.0, 1.0], width: 3, height: 2 }, "Green").unwrap();
        let push = graph.add(NodeOp::Push { max_frames, fallback_frame: Some(1) }, "Memory").unwrap();
        graph.connect(red, push, 0).unwrap();
        graph.connect(green, push, 1).unwrap();
        let pull = graph.add(NodeOp::Pull { source: "Memory".into(), offset: 1 }, "Read Previous").unwrap();
        graph.validate().unwrap();
        (graph, push, pull, green)
    }

    fn sample(executor: &PacketExecutor, node: NodeId, frame: i32) -> [f32; 4] {
        executor.rgba_region_frame(node, 0, frame, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap()[0].rgba
    }

    #[test]
    fn push_pull_reads_previous_frame_across_distinct_executors() {
        let (graph, push, pull, _) = scene(4);
        let first = executor(graph.clone(), push);
        assert_eq!(sample(&first, push, 1), [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(sample(&first, push, 2), [1.0, 0.0, 0.0, 1.0]);
        let second = executor(graph.clone(), pull);
        assert_eq!(sample(&second, pull, 3), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(sample(&second, pull, 2), [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(sample(&second, pull, 4), [1.0, 0.0, 0.0, 1.0]);
        let recreated: Graph = serde_json::from_str(&serde_json::to_string(&graph).unwrap()).unwrap();
        recreated.validate().unwrap();
        assert_eq!(sample(&executor(recreated, pull), pull, 3), [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn forced_fallback_keeps_primary_non_raster_channels() {
        let mut graph = Graph::new();
        let point = graph.add(NodeOp::point_default(), "Point data").unwrap();
        let emit = graph.add(NodeOp::particle_emit_default(), "Particle Emit").unwrap();
        let fallback = graph.add(NodeOp::Background { rgba: [0.0, 0.5, 0.0, 1.0], width: 3, height: 2 }, "Fallback raster").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 8, fallback_frame: Some(1) }, "Memory with channels").unwrap();
        graph.connect(point, emit, 0).unwrap();
        graph.connect(emit, push, 0).unwrap();
        graph.connect(fallback, push, 1).unwrap();
        graph.validate().unwrap();
        let runtime = executor(graph, push);
        let output = runtime.request_frame(push, 0, 1, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        assert_eq!(output.point("point"), Some([0.0, 0.0]));
        assert!(output.particles().is_some());
        assert_eq!(output.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [0.0, 0.5, 0.0, 1.0]);
    }

    #[test]
    fn pull_restores_all_channels_from_forced_fallback_frame() {
        let mut graph = Graph::new();
        let point = graph.add(NodeOp::point_default(), "Point data").unwrap();
        let emit = graph.add(NodeOp::particle_emit_default(), "Particle Emit").unwrap();
        let fallback = graph.add(NodeOp::Background { rgba: [0.0, 0.5, 0.0, 1.0], width: 3, height: 2 }, "Fallback raster").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 8, fallback_frame: Some(1) }, "Memory full packet").unwrap();
        let pull = graph.add(NodeOp::Pull { source: "Memory full packet".into(), offset: 1 }, "Read full packet").unwrap();
        graph.connect(point, emit, 0).unwrap();
        graph.connect(emit, push, 0).unwrap();
        graph.connect(fallback, push, 1).unwrap();
        graph.validate().unwrap();
        let producer = executor(graph.clone(), push);
        let pushed = producer.request_frame(push, 0, 1, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        assert!(pushed.particles().is_some());
        let reader = executor(graph, pull);
        let pulled = reader.request_frame(pull, 0, 2, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        assert_eq!(pulled.point("point"), Some([0.0, 0.0]));
        assert!(pulled.particles().is_some());
        assert_eq!(pulled.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [0.0, 0.5, 0.0, 1.0]);
    }

    #[test]
    fn uncached_pull_replays_particle_feedback_before_rendering_requested_frame() {
        let mut graph = Graph::new();
        let pull = graph.add(NodeOp::Pull { source: "Replay particle history".into(), offset: 1 }, "Previous particles").unwrap();
        let mut emit_op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { rate, .. } = &mut emit_op { *rate = 2; }
        let emit = graph.add(emit_op, "Emit particles").unwrap();
        let simulate = graph.add(NodeOp::particle_simulate_default(), "Advance particles").unwrap();
        let background = graph.add(NodeOp::Background { rgba: [0.25, 0.5, 0.75, 1.0], width: 3, height: 2 }, "Fallback frame").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 8, fallback_frame: Some(1) }, "Replay particle history").unwrap();
        graph.connect(pull, emit, 0).unwrap();
        graph.connect(emit, simulate, 0).unwrap();
        graph.connect(simulate, push, 0).unwrap();
        graph.connect(background, push, 1).unwrap();
        graph.validate().unwrap();
        let reader = executor(graph, pull);
        let region = Region { x: 0, y: 0, width: 3, height: 2 };
        let previous = reader.request_frame(pull, 0, 4, region).unwrap();
        let particles = &previous.particles().expect("Pull must keep the particle system").particles;
        assert_eq!(particles.len(), 6);
        assert!(particles.iter().any(|p| p.born == 1.0));
        assert!(particles.iter().any(|p| p.born == 2.0));
        assert!(particles.iter().any(|p| p.born == 3.0));
        assert!(previous.raster(RASTER_CHANNEL).is_ok());
        let current = reader.request_frame(push, 0, 4, region).unwrap();
        assert_eq!(current.particles().unwrap().particles.len(), 8);
    }

    #[test]
    fn particle_feedback_with_one_cached_frame_reuses_full_packet_across_roi_requests() {
        let mut graph = Graph::new();
        let pull = graph.add(NodeOp::Pull { source: "One frame memory".into(), offset: 1 }, "Previous particle state").unwrap();
        let mut emit_op = NodeOp::particle_emit_default();
        if let NodeOp::ParticleEmit { rate, .. } = &mut emit_op { *rate = 2; }
        let emit = graph.add(emit_op, "Emit into feedback").unwrap();
        let simulate = graph.add(NodeOp::particle_simulate_default(), "Simulate feedback").unwrap();
        let background = graph.add(NodeOp::Background { rgba: [0.1,0.2,0.3,1.0], width: 3, height: 2 }, "Fallback image").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 1, fallback_frame: Some(1) }, "One frame memory").unwrap();
        graph.connect(pull, emit, 0).unwrap();
        graph.connect(emit, simulate, 0).unwrap();
        graph.connect(simulate, push, 0).unwrap();
        graph.connect(background, push, 1).unwrap();
        graph.validate().unwrap();
        let runtime = executor(graph, pull);
        let first = runtime.request_frame(pull, 0, 4, Region { x:0,y:0,width:1,height:2 }).unwrap();
        let second = runtime.request_frame(pull, 0, 4, Region { x:1,y:0,width:2,height:2 }).unwrap();
        assert_eq!(first.particles().unwrap().particles.len(), 6);
        assert_eq!(second.particles().unwrap().particles.len(), 6);
        assert_eq!(first.raster(RASTER_CHANNEL).unwrap().region.width, 1);
        assert_eq!(second.raster(RASTER_CHANNEL).unwrap().region.width, 2);
    }

    #[test]
    fn uncached_pull_preserves_point_and_forced_fallback_raster() {
        let mut graph = Graph::new();
        let point = graph.add(NodeOp::point_default(), "Point data for cold history").unwrap();
        let background = graph.add(NodeOp::Background { rgba: [0.1, 0.2, 0.3, 1.0], width: 3, height: 2 }, "Fallback with cold data").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 2, fallback_frame: Some(3) }, "Cold full packet").unwrap();
        let pull = graph.add(NodeOp::Pull { source: "Cold full packet".into(), offset: 1 }, "Cold previous").unwrap();
        graph.connect(point, push, 0).unwrap();
        graph.connect(background, push, 1).unwrap();
        graph.validate().unwrap();
        let reader = executor(graph, pull);
        let packet = reader.request_frame(pull, 0, 4, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        assert_eq!(packet.point("point"), Some([0.0, 0.0]));
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [0.1, 0.2, 0.3, 1.0]);
    }

    #[test]
    fn same_frame_pull_miss_uses_fallback_without_recursion() {
        let mut graph = Graph::new();
        let pull = graph.add(NodeOp::Pull { source: "Zero delay owner".into(), offset: 0 }, "Zero delay reader").unwrap();
        let fallback = graph.add(NodeOp::Background { rgba: [0.0, 0.25, 0.5, 1.0], width: 3, height: 2 }, "Zero delay fallback").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 8, fallback_frame: None }, "Zero delay owner").unwrap();
        graph.connect(pull, push, 0).unwrap();
        graph.connect(fallback, push, 1).unwrap();
        graph.validate().unwrap();
        let reader = executor(graph, pull);
        let packet = reader.request_frame(pull, 0, 3, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [0.0, 0.25, 0.5, 1.0]);
    }

    #[test]
    fn pull_evaluates_missing_forced_frame_and_preserves_channels() {
        let mut graph = Graph::new();
        let point = graph.add(NodeOp::point_default(), "Unrendered point").unwrap();
        let fallback = graph.add(NodeOp::Background { rgba: [0.0, 0.5, 0.0, 1.0], width: 3, height: 2 }, "Fallback image").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 8, fallback_frame: Some(1) }, "Unsaved memory").unwrap();
        let pull = graph.add(NodeOp::Pull { source: "Unsaved memory".into(), offset: 1 }, "Read missing").unwrap();
        graph.connect(point, push, 0).unwrap();
        graph.connect(fallback, push, 1).unwrap();
        graph.validate().unwrap();
        let reader = executor(graph, pull);
        let packet = reader.request_frame(pull, 0, 2, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        assert_eq!(packet.point("point"), Some([0.0, 0.0]));
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba, [0.0, 0.5, 0.0, 1.0]);
    }

    #[test]
    fn push_max_frames_eviction_is_expressed_in_distinct_frame_keys() {
        let (graph, push, pull, _) = scene(2);
        let producer = executor(graph.clone(), push);
        for frame in [2, 3, 4] { assert_eq!(sample(&producer, push, frame), [1.0, 0.0, 0.0, 1.0]); }
        let reader = executor(graph, pull);
        assert_eq!(sample(&reader, pull, 3), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(sample(&reader, pull, 4), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(sample(&reader, pull, 5), [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn absent_history_does_not_invent_particle_system_or_raster() {
        let packet = PacketExecutor::temporal_blank(RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, frame: 1, canvas: (3, 2) }).unwrap();
        assert!(packet.particles().is_none());
        assert!(packet.raster(RASTER_CHANNEL).is_err());
        assert!(packet.channels().is_empty());
    }

    #[test]
    fn absent_push_returns_no_channels_without_implicit_evaluation() {
        let (mut graph, _push, pull, _) = scene(2);
        graph.set_op(pull, NodeOp::Pull { source: "Does not exist".into(), offset: 1 }).unwrap();
        let reader = executor(graph, pull);
        let packet = reader.request_frame(pull, 0, 6, Region { x: 0, y: 0, width: 3, height: 2 }).unwrap();
        assert!(packet.raster(RASTER_CHANNEL).is_err());
        assert!(packet.particles().is_none());
    }

    #[test]
    fn forced_push_without_fallback_produces_no_image_but_stores_particle_history() {
        let mut graph = Graph::new();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Emitter").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 2, fallback_frame: Some(1) }, "Empty fallback memory").unwrap();
        let pull = graph.add(NodeOp::Pull { source: "Empty fallback memory".into(), offset: 1 }, "Read history").unwrap();
        graph.connect(emitter, push, 0).unwrap();
        let runtime = executor(graph, push).with_node_diagnostics(true);
        let roi = Region { x: 0, y: 0, width: 3, height: 2 };
        let blank = runtime.request_frame(push, 0, 1, roi).unwrap();
        assert!(blank.raster(RASTER_CHANNEL).is_err());
        assert!(blank.particles().is_none());
        let second = runtime.request_frame(push, 0, 1, roi).unwrap();
        assert!(second.raster(RASTER_CHANNEL).is_err());
        assert_eq!(runtime.node_diagnostics().get(&(1, push)).unwrap().executions, 1);
        assert_eq!(runtime.node_diagnostics().get(&(1, push)).unwrap().cache_hits, 1);
        let previous = runtime.request_frame(pull, 0, 2, roi).unwrap();
        assert_eq!(previous.particles().unwrap().particles.len(), 16);
        assert!(previous.raster(RASTER_CHANNEL).is_err());
    }

    #[test]
    fn uncached_pull_replay_reads_saved_history_instead_of_empty_push_output() {
        let mut graph = Graph::new();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Source particles").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 1, fallback_frame: Some(1) }, "History without fallback").unwrap();
        let pull = graph.add(NodeOp::Pull { source: "History without fallback".into(), offset: 1 }, "Previous source particles").unwrap();
        graph.connect(emitter, push, 0).unwrap();
        let runtime = executor(graph, pull);
        let region = Region { x: 0, y: 0, width: 3, height: 2 };
        let output = runtime.request_frame(pull, 0, 2, region).unwrap();
        assert_eq!(output.particles().unwrap().particles.len(), 16);
        assert!(output.raster(RASTER_CHANNEL).is_err());
    }

    #[test]
    fn missing_push_fallback_does_not_advertise_raster_on_first_frame() {
        let mut graph = Graph::new();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Source data").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 2, fallback_frame: Some(1) }, "Output description").unwrap();
        graph.connect(emitter, push, 0).unwrap();
        let runtime = executor(graph, push);
        let described = runtime.output_descriptions(push).unwrap();
        assert!(described[0].channels.iter().all(|channel| !matches!(&channel.contract, ChannelContract::Raster(_) | ChannelContract::Particles)));
    }

    #[test]
    fn feedback_renderer_evaluates_one_full_frame_instead_of_repeating_small_bands() {
        let mut graph = Graph::new();
        let previous = graph.add(NodeOp::Pull { source: "Frame memory".into(), offset: 1 }, "Previous").unwrap();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Emit").unwrap();
        let simulate = graph.add(NodeOp::particle_simulate_default(), "Simulate").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 1, fallback_frame: Some(1) }, "Frame memory").unwrap();
        let merge = graph.add(NodeOp::Merge { operation: composition_core::MergeOperation::Transient, mix: 1.0, format_source: composition_core::MergeFormatSource::B, swap: false }, "Store").unwrap();
        let rendered = graph.add(NodeOp::particle_render_default(), "Particles").unwrap();
        let viewer = graph.add(NodeOp::Viewer, "Viewer").unwrap();
        graph.connect(previous, emitter, 0).unwrap();
        graph.connect(emitter, simulate, 0).unwrap();
        graph.connect(simulate, push, 0).unwrap();
        graph.connect(simulate, merge, 0).unwrap();
        graph.connect(push, merge, 1).unwrap();
        graph.connect(merge, rendered, 0).unwrap();
        graph.connect(rendered, viewer, 0).unwrap();
        let mut render = RenderSettings::for_output(viewer, 4, 3);
        render.first_frame = 1;
        render.last_frame = 4;
        render.stripe_rows = 1;
        render.workers = 4;
        let prepared = Arc::new(PreparedGraph::new(graph, render).unwrap());
        let executor = PacketExecutor::new(prepared, Arc::new(composition_node_api::EmptySource)).unwrap().with_node_diagnostics(true);
        let region = Region { x: 0, y: 0, width: 4, height: 3 };
        assert_eq!(executor.render_raster_frame(viewer, 0, 1, region, false).unwrap().0.len(), 12);
        let report = executor.node_diagnostics();
        assert_eq!(report.get(&(1, emitter)).unwrap().executions, 1);
        assert_eq!(report.get(&(1, simulate)).unwrap().executions, 1);
        assert_eq!(report.get(&(1, push)).unwrap().executions, 1);
        assert_eq!(report.get(&(1, merge)).unwrap().executions, 1);
        assert_eq!(report.get(&(1, rendered)).unwrap().executions, 1);
        assert_eq!(executor.render_raster_frame(viewer, 0, 2, region, false).unwrap().0.len(), 12);
        assert_eq!(executor.node_diagnostics().get(&(2, push)).unwrap().executions, 1);
    }

    #[test]
    fn particle_modifier_uses_full_sample_raster_across_stripes() {
        use composition_core::{ParticleAttribute, ParticleModifyOperation, ParticleSampleChannel};
        let mut graph = Graph::new();
        let point = graph.add(NodeOp::Point { points: vec![composition_core::NamedPoint { name: "test".into(), position: [1.5, 3.5], rgba: [1.0; 4] }] }, "Point").unwrap();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Emit").unwrap();
        let field = graph.add(NodeOp::Background { rgba: [0.5, 0.0, 0.0, 1.0], width: 4, height: 4 }, "Field").unwrap();
        let modify = graph.add(NodeOp::ParticleModify { activate: true, attribute: ParticleAttribute::Mass, channel: ParticleSampleChannel::Red, scale: 4.0, operation: ParticleModifyOperation::Replace }, "Modify").unwrap();
        graph.connect(point, emitter, 0).unwrap();
        graph.connect(emitter, modify, 0).unwrap();
        graph.connect(field, modify, 1).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(modify, 4, 4)).unwrap());
        let runtime = PacketExecutor::new(prepared, Arc::new(composition_node_api::EmptySource)).unwrap().with_node_diagnostics(true);
        let first = runtime.request_frame(modify, 0, 1, Region { x: 0, y: 0, width: 4, height: 1 }).unwrap();
        let second = runtime.request_frame(modify, 0, 1, Region { x: 0, y: 3, width: 4, height: 1 }).unwrap();
        assert!(!first.particles().unwrap().particles.is_empty());
        assert!(first.particles().unwrap().particles.iter().all(|p| p.mass == 2.0));
        assert_eq!(first.particles(), second.particles());
        assert_eq!(runtime.node_diagnostics().get(&(1, modify)).unwrap().executions, 1);
    }

    #[test]
    fn particle_data_is_computed_once_across_render_stripes() {
        let mut graph = Graph::new();
        let previous = graph.add(NodeOp::Pull { source: "Stripe history".into(), offset: 1 }, "Previous state").unwrap();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Emit global state").unwrap();
        let simulate = graph.add(NodeOp::particle_simulate_default(), "Advance global state").unwrap();
        let push = graph.add(NodeOp::Push { max_frames: 2, fallback_frame: Some(1) }, "Stripe history").unwrap();
        let merge = graph.add(NodeOp::Merge { operation: composition_core::MergeOperation::Transient, mix: 1.0, format_source: composition_core::MergeFormatSource::B, swap: false }, "Keep state").unwrap();
        let render = graph.add(NodeOp::particle_render_default(), "Draw particles").unwrap();
        graph.connect(previous, emitter, 0).unwrap();
        graph.connect(emitter, simulate, 0).unwrap();
        graph.connect(simulate, push, 0).unwrap();
        graph.connect(simulate, merge, 0).unwrap();
        graph.connect(push, merge, 1).unwrap();
        graph.connect(merge, render, 0).unwrap();
        let settings = RenderSettings::for_output(render, 10, 17);
        let prepared = Arc::new(PreparedGraph::new(graph, settings).unwrap());
        let runtime = PacketExecutor::new(prepared, Arc::new(composition_node_api::EmptySource)).unwrap().with_node_diagnostics(true);
        std::thread::scope(|scope| {
            let runtime = &runtime;
            for y in 0..17 {
                scope.spawn(move || {
                    let band = Region { x: 0, y, width: 10, height: 1 };
                    assert_eq!(runtime.request_frame(render, 0, 1, band).unwrap().raster(RASTER_CHANNEL).unwrap().region, band);
                });
            }
        });
        let stats = runtime.node_diagnostics();
        assert_eq!(stats.get(&(1, emitter)).unwrap().executions, 1);
        assert_eq!(stats.get(&(1, simulate)).unwrap().executions, 1);
        assert_eq!(stats.get(&(1, push)).unwrap().executions, 1);
        assert_eq!(stats.get(&(1, merge)).unwrap().executions, 1);
        assert_eq!(stats.get(&(1, render)).unwrap().executions, 17);
    }

    #[test]
    fn particle_cache_is_invalidated_by_a_local_dirty_region() {
        let mut graph = Graph::new();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Mutable particles").unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(emitter, 12, 20)).unwrap());
        let runtime = PacketExecutor::new(prepared, Arc::new(composition_node_api::EmptySource)).unwrap().with_node_diagnostics(true);
        let first = Region { x: 0, y: 0, width: 12, height: 3 };
        let modified = Region { x: 0, y: 12, width: 12, height: 3 };
        runtime.request_frame(emitter, 0, 1, first).unwrap();
        runtime.request_frame(emitter, 0, 1, modified).unwrap();
        assert_eq!(runtime.node_diagnostics().get(&(1, emitter)).unwrap().executions, 1);
        runtime.mark_output_dirty(emitter, 0, Some(1), Some(modified)).unwrap();
        runtime.request_frame(emitter, 0, 1, first).unwrap();
        assert_eq!(runtime.node_diagnostics().get(&(1, emitter)).unwrap().executions, 2);
    }

    #[test]
    fn particle_render_keeps_source_raster_at_each_roi() {
        let mut graph = Graph::new();
        let background = graph.add(NodeOp::Background { rgba: [0.2, 0.4, 0.6, 1.0], width: 8, height: 10 }, "Background").unwrap();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Add particle channel").unwrap();
        let simulate = graph.add(NodeOp::particle_simulate_default(), "Advance particles").unwrap();
        let render = graph.add(NodeOp::particle_render_default(), "Draw onto background").unwrap();
        graph.connect(background, emitter, 0).unwrap();
        graph.connect(emitter, simulate, 0).unwrap();
        graph.connect(simulate, render, 0).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(render, 8, 10)).unwrap());
        let runtime = PacketExecutor::new(prepared, Arc::new(composition_node_api::EmptySource)).unwrap();
        for y in [2, 6] {
            let band = Region { x: 0, y, width: 8, height: 2 };
            let rendered = runtime.request_frame(render, 0, 1, band).unwrap();
            let raster = rendered.raster(RASTER_CHANNEL).unwrap();
            assert_eq!(raster.region, band);
            assert_eq!(raster.pixels.len(), 16);
            assert_eq!(raster.pixels[7].rgba, [0.2, 0.4, 0.6, 1.0]);
        }
    }

    #[test]
    fn independent_background_is_rendered_per_roi_without_repeating_simulation() {
        let mut graph = Graph::new();
        let emitter = graph.add(NodeOp::particle_emit_default(), "Global particles").unwrap();
        let simulate = graph.add(NodeOp::particle_simulate_default(), "One simulation").unwrap();
        let background = graph.add(NodeOp::Background { rgba: [0.1, 0.2, 0.3, 1.0], width: 8, height: 10 }, "Independent background").unwrap();
        let render = graph.add(NodeOp::particle_render_default(), "Render bands").unwrap();
        graph.connect(emitter, simulate, 0).unwrap();
        graph.connect(simulate, render, 0).unwrap();
        graph.connect(background, render, 1).unwrap();
        let prepared = Arc::new(PreparedGraph::new(graph, RenderSettings::for_output(render, 8, 10)).unwrap());
        let runtime = PacketExecutor::new(prepared, Arc::new(composition_node_api::EmptySource)).unwrap().with_node_diagnostics(true);
        for y in 0..10 {
            let band = Region { x: 0, y, width: 8, height: 1 };
            assert_eq!(runtime.request_frame(render, 0, 1, band).unwrap().raster(RASTER_CHANNEL).unwrap().region, band);
        }
        let stats = runtime.node_diagnostics();
        assert_eq!(stats.get(&(1, emitter)).unwrap().executions, 1);
        assert_eq!(stats.get(&(1, simulate)).unwrap().executions, 1);
        assert_eq!(stats.get(&(1, background)).unwrap().executions, 10);
        assert_eq!(stats.get(&(1, render)).unwrap().executions, 10);
    }

    #[test]
    fn temporal_input_and_output_contracts_survive_json() {
        let (graph, push, pull, _) = scene(4);
        assert_eq!(graph.node(push).unwrap().inputs.len(), 2);
        assert_eq!(graph.node(pull).unwrap().inputs.len(), 0);
        assert_eq!(graph.node(push).unwrap().outputs[0].kind, composition_core::OutputKind::Image);
        assert_eq!(graph.node(pull).unwrap().outputs[0].kind, composition_core::OutputKind::Image);
        let restored: Graph = serde_json::from_value(serde_json::to_value(graph).unwrap()).unwrap();
        assert_eq!(restored.node(push).unwrap().op, NodeOp::Push { max_frames: 4, fallback_frame: Some(1) });
        assert_eq!(restored.node(pull).unwrap().op, NodeOp::Pull { source: "Memory".into(), offset: 1 });
    }
}
