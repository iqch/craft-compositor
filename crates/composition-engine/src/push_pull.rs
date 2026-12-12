//! Volatile, graph-scoped temporal packet cache for Push / Pull.
//! Nothing here is serialized into a document. Entries are keyed by the
//! dependencies of a Push, so changing a Viewer/Pull location does not erase
//! history, while editing the producing branch naturally changes the scope.
use composition_core::{Graph, NodeId, NodeOp, Pixel};
use composition_node_api::{Channel, Packet, Raster, Region};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

const GLOBAL_LIMIT: usize = 256 * 1024 * 1024;
type Owner = (u64, NodeId);
type EntryKey = (Owner, i32, Region, (u32, u32));

#[derive(Default)]
struct History {
    frames: VecDeque<i32>,
    capacity: usize,
}

#[derive(Default)]
struct Store {
    entries: HashMap<EntryKey, Arc<Packet>>,
    history: HashMap<Owner, History>,
    insertion_order: VecDeque<EntryKey>,
    bytes: usize,
}

static CACHE: OnceLock<Mutex<Store>> = OnceLock::new();
fn cache() -> &'static Mutex<Store> { CACHE.get_or_init(|| Mutex::new(Store::default())) }

/// A cache scope follows only the connected producer/fallback subgraph.
/// A disconnected Pull outside that branch can be edited without losing frames.
pub(super) fn scope(graph: &Graph, root: NodeId) -> u64 {
    let mut visited = HashSet::new();
    let mut pending = vec![root];
    let mut nodes = Vec::new();
    while let Some(id) = pending.pop() {
        if !visited.insert(id) { continue; }
        if let Some(node) = graph.node(id) {
            pending.extend(node.inputs.iter().flatten().copied());
            nodes.push(node);
        }
    }
    nodes.sort_by_key(|node| node.id);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    if let Ok(encoded) = serde_json::to_vec(&nodes) { encoded.hash(&mut hasher); }
    hasher.finish()
}

fn purge(store: &mut Store, key: EntryKey) {
    if let Some(old) = store.entries.remove(&key) {
        store.bytes = store.bytes.saturating_sub(old.bytes_estimate());
    }
    store.insertion_order.retain(|item| *item != key);
}

/// Save the source result (not the fallback). Retain at most `capacity` distinct
/// frame keys for this Push and never exceed the process-wide memory budget.
pub(super) fn save(owner: Owner, frame: i32, region: Region, canvas: (u32, u32), packet: Arc<Packet>, capacity: usize) {
    let size = packet.bytes_estimate();
    if size > GLOBAL_LIMIT { return; }
    let mut state = cache().lock().unwrap_or_else(|e| e.into_inner());
    let key = (owner, frame, region, canvas);
    purge(&mut state, key);
    let history = state.history.entry(owner).or_default();
    history.capacity = capacity.clamp(1, 512);
    if !history.frames.contains(&frame) { history.frames.push_back(frame); }
    state.bytes = state.bytes.saturating_add(size);
    state.entries.insert(key, packet);
    state.insertion_order.push_back(key);
    loop {
        let over = state.history.get(&owner).is_some_and(|history| history.frames.len() > history.capacity);
        if !over { break; }
        let first = state.history.get_mut(&owner).and_then(|history| history.frames.pop_front());
        if let Some(old_frame) = first {
            let keys: Vec<_> = state.entries.keys().filter(|key| key.0 == owner && key.1 == old_frame).copied().collect();
            for key in keys { purge(&mut state, key); }
        }
    }
    while state.bytes > GLOBAL_LIMIT {
        let Some(oldest) = state.insertion_order.front().copied() else { break; };
        purge(&mut state, oldest);
        let still_exists = state.entries.keys().any(|key| key.0 == oldest.0 && key.1 == oldest.1);
        if !still_exists {
            if let Some(history) = state.history.get_mut(&oldest.0) { history.frames.retain(|frame| *frame != oldest.1); }
        }
    }
}

/// Produce a packet for this ROI from a cached raster or a collection of ROI
/// strips. Non-raster channels are copied unchanged; no old dirty stamp is
/// authoritative (the PacketExecutor installs the current stamp afterwards).
pub(super) fn subset(parts: &[Arc<Packet>], target: Region) -> Option<Packet> {
    let prototype = parts.first()?;
    let mut result = Packet::new();
    for (name, channel) in prototype.channels() {
        if let Channel::Raster(_) = channel {
            let count = (target.width as usize).checked_mul(target.height as usize)?;
            let mut samples = vec![Pixel { rgba: [0.0; 4] }; count];
            let mut filled = vec![false; count];
            for part in parts {
                let Some(Channel::Raster(raster)) = part.channel(name) else { continue; };
                let left = raster.region.x.max(target.x);
                let top = raster.region.y.max(target.y);
                let right = raster.region.x.saturating_add(raster.region.width).min(target.x.saturating_add(target.width));
                let bottom = raster.region.y.saturating_add(raster.region.height).min(target.y.saturating_add(target.height));
                for y in top..bottom {
                    for x in left..right {
                        let dest = (y-target.y) as usize * target.width as usize + (x-target.x) as usize;
                        let source = (y-raster.region.y) as usize * raster.region.width as usize + (x-raster.region.x) as usize;
                        samples[dest] = raster.pixels[source];
                        filled[dest] = true;
                    }
                }
            }
            if filled.iter().any(|value| !*value) { return None; }
            result.insert(name.clone(), Channel::Raster(Raster::new(target, samples).ok()?)).ok()?;
            result.copy_transform_from(name, prototype, name).ok()?;
        } else if name != composition_node_api::DIRTY_CHANNEL {
            result.copy_channel_from(name, prototype, name).ok()?;
        }
    }
    Some(result)
}

pub(super) fn read(owner: Owner, frame: i32, region: Region, canvas: (u32, u32)) -> Option<Packet> {
    let parts = {
        let state = cache().lock().unwrap_or_else(|e| e.into_inner());
        let exact = (owner, frame, region, canvas);
        if let Some(packet) = state.entries.get(&exact) { return Some((**packet).clone()); }
        state.entries.iter().filter(|(key, _)| key.0 == owner && key.1 == frame && key.3 == canvas).map(|(_, value)| Arc::clone(value)).collect::<Vec<_>>()
    };
    subset(&parts, region)
}

pub(super) fn lookup(graph: &Graph, name: &str) -> Result<Option<(NodeId, Option<i32>)>, String> {
    if name.is_empty() { return Ok(None); }
    let mut hits = graph.nodes().iter().filter_map(|node| {
        if node.name == name && !node.disabled {
            if let NodeOp::Push { fallback_frame, .. } = &node.op { return Some((node.id, *fallback_frame)); }
        }
        None
    });
    let first = hits.next();
    if hits.next().is_some() { return Err(format!("Pull source name '{name}' refers to multiple Push nodes; rename them uniquely")); }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_node_api::RASTER_CHANNEL;

    fn item(region: Region, rgba: [f32; 4]) -> Arc<Packet> {
        let mut packet = Packet::new();
        packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(region, vec![Pixel { rgba }; (region.width*region.height) as usize]).unwrap())).unwrap();
        packet.insert("point", Channel::Point([12.0, 33.0])).unwrap();
        Arc::new(packet)
    }

    #[test]
    fn assembles_roi_stripes_and_keeps_spatial_channels() {
        let scope = 0x421_u64;
        let owner = (scope, 8123);
        save(owner, 14, Region { x: 0, y: 0, width: 2, height: 1 }, (2,2), item(Region { x: 0, y: 0, width: 2, height: 1 }, [0.2,0.3,0.4,1.0]), 2);
        save(owner, 14, Region { x: 0, y: 1, width: 2, height: 1 }, (2,2), item(Region { x: 0, y: 1, width: 2, height: 1 }, [0.8,0.7,0.6,1.0]), 2);
        let merged = read(owner, 14, Region { x: 0, y: 0, width: 2, height: 2 }, (2,2)).unwrap();
        assert_eq!(merged.point("point"), Some([12.0,33.0]));
        assert_eq!(merged.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba[0], 0.2);
        assert_eq!(merged.raster(RASTER_CHANNEL).unwrap().pixels[3].rgba[0], 0.8);
        save(owner, 15, Region { x: 0, y: 0, width: 2, height: 2 }, (2,2), item(Region { x: 0, y: 0, width: 2, height: 2 }, [1.0,0.0,0.0,1.0]), 2);
        save(owner, 16, Region { x: 0, y: 0, width: 2, height: 2 }, (2,2), item(Region { x: 0, y: 0, width: 2, height: 2 }, [1.0,0.0,0.0,1.0]), 2);
        assert!(read(owner, 14, Region { x: 0, y: 0, width: 2, height: 2 }, (2,2)).is_none());
    }
}
