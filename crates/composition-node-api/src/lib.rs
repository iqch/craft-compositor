#![forbid(unsafe_code)]

use composition_core::{ContextNode, Graph, Node, NodeId, Pixel};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RASTER_CHANNEL: &str = "raster";
pub const PARTICLES_CHANNEL: &str = "particles";
pub const CURVE_CHANNEL: &str = "curve";
pub const CURVES_CHANNEL: &str = "curves";
/// Authored native CN.007 documents, not flattened evaluated contours.
pub const NATIVE_CURVES_CHANNEL: &str = "native.curves";
pub const RAMP_CHANNEL: &str = "ramp";
pub const DIRTY_CHANNEL: &str = "dirty";
pub const SIZE_CHANNEL: &str = "size";
pub const RASTER_INFO_CHANNEL: &str = "raster info";

pub use composition_core::{Matrix3, matrix_multiply};
pub const IDENTITY_MATRIX: Matrix3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// A timestamp for a change to one named output. The wall-clock timestamp
/// records when the event occurred; revision breaks ties and handles clock
/// corrections. The timestamp is Unix time in nanoseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyStamp {
    pub timestamp_unix_ns: u128,
    pub revision: u64,
}

impl DirtyStamp {
    pub fn now(revision: u64) -> Self {
        let timestamp_unix_ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        Self { timestamp_unix_ns, revision }
    }
}

pub use composition_core::{AlphaMode, RasterFormat, RasterInfo, SampleFormat};

#[derive(Clone, Debug, PartialEq)]
pub enum ChannelContract {
    Raster(RasterFormat),
    RasterInfo,
    Curve,
    Curves,
    NativeCurves,
    Spline,
    Ramp,
    Static,
    Int2,
    Point,
    PointRgba,
    Matrix,
    Particles,
    Animated,
    Binary,
    Dirty,
}

impl ChannelContract {
    pub fn data_family(&self) -> Option<&'static str> {
        match self {
            Self::Raster(_) | Self::RasterInfo => Some("raster"),
            Self::Curve | Self::Curves | Self::NativeCurves => Some("curve"),
            Self::Spline => Some("spline"),
            Self::Ramp => Some("ramp"),
            Self::Static => Some("static"),
            Self::Int2 => Some("int2"),
            Self::Point | Self::PointRgba => Some("point"),
            Self::Matrix => Some("matrix"),
            Self::Particles => Some("particles"),
            Self::Animated => Some("animated"),
            Self::Binary => Some("binary"),
            Self::Dirty => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelDescription {
    pub name: String,
    pub contract: ChannelContract,
}


#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    pub fn validate(self, canvas: (u32, u32)) -> Result<(), String> {
        if self.width == 0 || self.height == 0 || self.x.checked_add(self.width).is_none_or(|end| end > canvas.0) || self.y.checked_add(self.height).is_none_or(|end| end > canvas.1) {
            return Err(format!("invalid region {self:?} for canvas {canvas:?}"));
        }
        Ok(())
    }

    pub fn expand(self, pixels: u32, canvas: (u32, u32)) -> Self {
        let x = self.x.saturating_sub(pixels);
        let y = self.y.saturating_sub(pixels);
        let right = self.x.saturating_add(self.width).saturating_add(pixels).min(canvas.0);
        let bottom = self.y.saturating_add(self.height).saturating_add(pixels).min(canvas.1);
        Self { x, y, width: right - x, height: bottom - y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderRequest {
    pub region: Region,
    pub frame: i32,
    pub canvas: (u32, u32),
}

impl RenderRequest {
    pub fn with_region(self, region: Region) -> Result<Self, String> {
        region.validate(self.canvas)?;
        Ok(Self { region, ..self })
    }
}

#[derive(Clone, Debug)]
pub struct Raster {
    pub region: Region,
    pub pixels: Arc<[Pixel]>,
}

impl Raster {
    pub fn new(region: Region, pixels: Vec<Pixel>) -> Result<Self, String> {
        if region.width == 0 || region.height == 0 || (region.width as usize).checked_mul(region.height as usize) != Some(pixels.len()) {
            return Err("raster region dimensions do not match its pixels".into());
        }
        Ok(Self { region, pixels: pixels.into() })
    }
}

#[derive(Clone, Debug)]
pub struct AnimatedParameter {
    pub samples: Vec<(i32, Value)>,
}

impl AnimatedParameter {
    pub fn new(samples: Vec<(i32, Value)>) -> Result<Self, String> {
        if samples.is_empty() || samples.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
            return Err("animation samples require strictly ascending, unique frame numbers".into());
        }
        Ok(Self { samples })
    }

    pub fn sample_hold(&self, frame: i32) -> &Value {
        let index = self.samples.partition_point(|(time, _)| *time <= frame).saturating_sub(1);
        &self.samples[index].1
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Particle {
    pub id: u64,
    pub name: String,
    pub position: [f32; 2],
    pub velocity: [f32; 2],
    pub acceleration: [f32; 2],
    pub mass: f32,
    pub size: f32,
    pub age: f32,
    pub born: f32,
    pub lifetime: f32,
    pub color: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSystem {
    pub name: String,
    pub transform: [[f32; 3]; 3],
    pub particles: Vec<Particle>,
}

impl ParticleSystem {
    pub fn empty(name: impl Into<String>) -> Self {
        Self { name: name.into(), transform: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], particles: Vec::new() }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.len() > 1024 || self.transform.iter().flatten().any(|value| !value.is_finite()) || self.particles.len() > 1_000_000 { return Err("invalid particle system name, transform or count".into()); }
        let mut ids = std::collections::HashSet::new();
        for particle in &self.particles {
            if !ids.insert(particle.id) || particle.name.len() > 1024 || !particle.mass.is_finite() || particle.mass <= 0.0 || !particle.size.is_finite() || particle.size < 0.0 || !particle.age.is_finite() || !particle.born.is_finite() || !particle.lifetime.is_finite() || particle.lifetime <= 0.0 || particle.position.iter().chain(particle.velocity.iter()).chain(particle.acceleration.iter()).chain(particle.color.iter()).any(|value| !value.is_finite()) {
                return Err("invalid particle fields or duplicate ID".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub enum Channel {
    Raster(Raster),
    RasterInfo(RasterInfo),
    Curve(Arc<composition_core::PolyData>),
    Curves(Arc<Vec<composition_core::PolyData>>),
    /// Full authored CurveFile bundles, evaluated by the host at a particular frame.
    /// RGB at zero alpha is never destroyed by a premultiplication step here.
    NativeCurves(Arc<Vec<craft_nurbs::CurveFile>>),
    Spline(Arc<composition_core::SplineData>),
    Ramp(Arc<composition_core::RampOutput>),
    Static(Value),
    Int2([i32; 2]),
    Point([f32; 2]),
    PointRgba { position: [f32; 2], rgba: [f32; 4] },
    Matrix([[f32; 3]; 3]),
    Particles(Arc<ParticleSystem>),
    Animated(Arc<AnimatedParameter>),
    Binary(Arc<[u8]>),
    Dirty(Arc<[String]>),
}

impl Channel {
    pub fn same_data(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Raster(a), Self::Raster(b)) => a.region == b.region && Arc::ptr_eq(&a.pixels, &b.pixels),
            (Self::RasterInfo(a), Self::RasterInfo(b)) => a == b,
            (Self::Curve(a), Self::Curve(b)) => Arc::ptr_eq(a, b),
            (Self::Curves(a), Self::Curves(b)) => Arc::ptr_eq(a, b),
            (Self::NativeCurves(a), Self::NativeCurves(b)) => Arc::ptr_eq(a, b),
            (Self::Spline(a), Self::Spline(b)) => Arc::ptr_eq(a, b),
            (Self::Ramp(a), Self::Ramp(b)) => Arc::ptr_eq(a, b),
            (Self::Static(a), Self::Static(b)) => a == b,
            (Self::Int2(a), Self::Int2(b)) => a == b,
            (Self::Point(a), Self::Point(b)) => a == b,
            (Self::PointRgba { position: ap, rgba: ac }, Self::PointRgba { position: bp, rgba: bc }) => ap == bp && ac == bc,
            (Self::Matrix(a), Self::Matrix(b)) => a == b,
            (Self::Particles(a), Self::Particles(b)) => Arc::ptr_eq(a, b),
            (Self::Animated(a), Self::Animated(b)) => Arc::ptr_eq(a, b),
            (Self::Binary(a), Self::Binary(b)) => Arc::ptr_eq(a, b),
            (Self::Dirty(a), Self::Dirty(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// Immutable creation metadata; travels with a channel without copying its payload.
/// `frame` and `composition_time_seconds` use the scene timeline, while
/// `created_unix_ns` records the actual wall-clock instant of evaluation.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelOrigin {
    pub creator_node: composition_core::NodeId,
    pub frame: i32,
    pub composition_time_seconds: f64,
    pub created_unix_ns: u128,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelModification {
    pub node: composition_core::NodeId,
    pub frame: i32,
    pub composition_time_seconds: f64,
    pub timestamp_unix_ns: u128,
}

#[derive(Clone, Debug, Default)]
pub struct Packet {
    channels: BTreeMap<String, Channel>,
    spatial_transforms: BTreeMap<String, Matrix3>,
    object_transforms: BTreeMap<String, BTreeMap<String, Matrix3>>,
    origins: BTreeMap<String, ChannelOrigin>,
    modifications: BTreeMap<String, ChannelModification>,
    dirty_stamp: Option<DirtyStamp>,
}

impl Packet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, name: impl Into<String>, channel: Channel) -> Result<(), String> {
        let name = name.into();
        if name.is_empty() || name.trim() != name || name.chars().any(char::is_control) {
            return Err("packet channel names must be nonempty and contain no outer whitespace or control characters".into());
        }
        if name == DIRTY_CHANNEL && !matches!(channel, Channel::Dirty(_)) {
            return Err("dirty is an engine-managed list of channel names".into());
        }
        if self.channels.contains_key(&name) {
            return Err(format!("duplicate packet channel {name}"));
        }
        match &channel {
            Channel::Point(value) if value.iter().any(|v| !v.is_finite()) => return Err(format!("point channel {name} must be finite")),
            Channel::PointRgba { position, rgba } if position.iter().chain(rgba.iter()).any(|v| !v.is_finite()) => return Err(format!("colored point channel {name} must be finite")),
            Channel::Matrix(value) if value.iter().flatten().any(|v| !v.is_finite()) => return Err(format!("matrix channel {name} must be finite")),
            Channel::Particles(value) => value.validate()?,
            _ => {},
        }
        self.channels.insert(name, channel);
        Ok(())
    }

    pub fn channel_transform(&self, name: &str) -> Option<Matrix3> {
        self.channels.contains_key(name).then(|| self.spatial_transforms.get(name).copied().unwrap_or(IDENTITY_MATRIX))
    }

    pub fn set_channel_transform(&mut self, name: &str, matrix: Matrix3) -> Result<(), String> {
        if !self.channels.contains_key(name) { return Err(format!("unknown spatial channel: {name}")); }
        if matrix.iter().flatten().any(|value| !value.is_finite()) { return Err("non-finite transform matrix".into()); }
        if matrix == IDENTITY_MATRIX { self.spatial_transforms.remove(name); } else { self.spatial_transforms.insert(name.into(), matrix); }
        Ok(())
    }

    pub fn append_channel_transform(&mut self, name: &str, operation: Matrix3) -> Result<(), String> {
        let previous = self.channel_transform(name).ok_or_else(|| format!("unknown channel: {name}"))?;
        self.set_channel_transform(name, matrix_multiply(operation, previous))
    }

    pub fn object_transform(&self, channel: &str, object: &str) -> Option<Matrix3> {
        let base = self.channel_transform(channel)?;
        Some(self.object_transforms.get(channel).and_then(|items| items.get(object)).copied().unwrap_or(base))
    }

    pub fn set_object_transform(&mut self, channel: &str, object: &str, matrix: Matrix3) -> Result<(), String> {
        if !self.channels.contains_key(channel) { return Err(format!("unknown channel: {channel}")); }
        if matrix.iter().flatten().any(|value| !value.is_finite()) { return Err("non-finite object transform".into()); }
        self.object_transforms.entry(channel.into()).or_default().insert(object.into(), matrix);
        Ok(())
    }

    pub fn append_object_transform(&mut self, channel: &str, object: &str, operation: Matrix3) -> Result<(), String> {
        let previous = self.object_transform(channel, object).ok_or_else(|| format!("unknown channel: {channel}"))?;
        let next = matrix_multiply(operation, previous);
        if next.iter().flatten().any(|value| !value.is_finite()) { return Err("non-finite object transform".into()); }
        self.object_transforms.entry(channel.into()).or_default().insert(object.into(), next);
        Ok(())
    }

    pub fn copy_transform_from(&mut self, target: &str, upstream: &Packet, name: &str) -> Result<(), String> {
        if let Some(matrix) = upstream.channel_transform(name) { self.set_channel_transform(target, matrix)?; }
        if let Some(items) = upstream.object_transforms.get(name) { self.object_transforms.insert(target.into(), items.clone()); }
        else { self.object_transforms.remove(target); }
        Ok(())
    }

    pub fn copy_channel_from(&mut self, target: &str, upstream: &Packet, name: &str) -> Result<(), String> {
        let channel = upstream.channel(name).ok_or_else(|| format!("unknown source channel: {name}"))?.clone();
        self.upsert(target, channel)?;
        self.copy_transform_from(target, upstream, name)?;
        self.clear_channel_origin(target);
        if let Some(origin) = upstream.channel_origin(name) { self.set_channel_origin(target, origin.clone())?; }
        if let Some(modification) = upstream.channel_last_modified(name) { self.set_channel_last_modified(target, modification.clone())?; }
        Ok(())
    }

    pub fn channel(&self, name: &str) -> Option<&Channel> {
        self.channels.get(name)
    }

    pub fn channels(&self) -> &BTreeMap<String, Channel> {
        &self.channels
    }

    /// Creator identity and both timeline and absolute creation timestamps.
    pub fn channel_origin(&self, name: &str) -> Option<&ChannelOrigin> {
        self.origins.get(name)
    }

    /// Metadata is kept outside Channel so Arc-backed raster/particle data stay shared.
    pub fn set_channel_origin(&mut self, name: &str, origin: ChannelOrigin) -> Result<(), String> {
        if !self.channels.contains_key(name) { return Err(format!("no channel {name} to set origin")); }
        if !origin.composition_time_seconds.is_finite() { return Err("origin composition time must be finite".into()); }
        self.origins.insert(name.to_owned(), origin);
        Ok(())
    }

    pub fn clear_channel_origin(&mut self, name: &str) {
        self.origins.remove(name);
        self.modifications.remove(name);
    }

    pub fn channel_last_modified(&self, name: &str) -> Option<&ChannelModification> {
        self.modifications.get(name)
    }

    pub fn set_channel_last_modified(&mut self, name: &str, value: ChannelModification) -> Result<(), String> {
        if !self.channels.contains_key(name) { return Err(format!("no channel {name} to set last modification")); }
        if !value.composition_time_seconds.is_finite() { return Err("last modification composition time must be finite".into()); }
        self.modifications.insert(name.to_owned(), value);
        Ok(())
    }

    pub fn upsert(&mut self, name: impl Into<String>, channel: Channel) -> Result<(), String> {
        let name = name.into();
        let previous = self.channels.remove(&name);
        if let Err(error) = self.insert(name.clone(), channel) {
            if let Some(value) = previous { self.channels.insert(name, value); }
            return Err(error);
        }
        self.spatial_transforms.remove(&name);
        self.object_transforms.remove(&name);
        Ok(())
    }

    pub fn point(&self, name: &str) -> Option<[f32; 2]> {
        match self.channel(name) { Some(Channel::Point(point)) => Some(*point), Some(Channel::PointRgba { position, .. }) => Some(*position), _ => None }
    }

    pub fn set_particles(&mut self, system: Arc<ParticleSystem>) -> Result<(), String> {
        system.validate()?;
        self.channels.insert(PARTICLES_CHANNEL.into(), Channel::Particles(system));
        Ok(())
    }

    pub fn particles(&self) -> Option<&ParticleSystem> {
        match self.channel(PARTICLES_CHANNEL) { Some(Channel::Particles(value)) => Some(value.as_ref()), _ => None }
    }

    pub fn matrix(&self, name: &str) -> Option<[[f32; 3]; 3]> {
        match self.channel(name) { Some(Channel::Matrix(matrix)) => Some(*matrix), _ => None }
    }

    pub fn inherit_spatial(&mut self, upstream: &Packet) -> Result<(), String> {
        for (name, channel) in upstream.channels() {
            if matches!(channel, Channel::Point(_) | Channel::PointRgba { .. } | Channel::Matrix(_) | Channel::Particles(_)) && !self.channels.contains_key(name) {
                self.insert(name.clone(), channel.clone())?;
                if let Some(matrix) = upstream.channel_transform(name) { self.set_channel_transform(name, matrix)?; }
                if let Some(items) = upstream.object_transforms.get(name) { self.object_transforms.insert(name.clone(), items.clone()); }
                if let Some(origin) = upstream.channel_origin(name) { self.set_channel_origin(name, origin.clone())?; }
            }
        }
        Ok(())
    }

    pub fn raster_info(&self) -> Option<&RasterInfo> {
        match self.channel(RASTER_INFO_CHANNEL) {
            Some(Channel::RasterInfo(info)) => Some(info),
            _ => None,
        }
    }

    pub fn set_raster_info(&mut self, info: RasterInfo) -> Result<(), String> {
        info.validate()?;
        self.channels.insert(RASTER_INFO_CHANNEL.into(), Channel::RasterInfo(info));
        Ok(())
    }

    pub fn raster(&self, name: &str) -> Result<&Raster, String> {
        match self.channel(name) {
            Some(Channel::Raster(raster)) => Ok(raster),
            Some(_) => Err(format!("channel {name} does not contain a raster")),
            None => Err(format!("packet has no raster channel {name}")),
        }
    }

    /// Internal timestamp for cache invalidation and output subscriptions.
    /// It is separate from the public dirty channel.
    pub fn set_dirty(&mut self, value: DirtyStamp) {
        self.dirty_stamp = Some(value);
    }

    pub fn dirty(&self) -> Option<DirtyStamp> {
        self.dirty_stamp
    }

    /// Names changed by the current node evaluation, not inherited changes.
    pub fn dirty_channels(&self) -> Option<&[String]> {
        match self.channels.get(DIRTY_CHANNEL) {
            Some(Channel::Dirty(names)) => Some(names.as_ref()),
            _ => None,
        }
    }

    pub fn set_dirty_channels(&mut self, names: impl IntoIterator<Item = String>) {
        let mut names: Vec<String> = names.into_iter().filter(|name| !name.is_empty() && name != DIRTY_CHANNEL).collect();
        names.sort_unstable();
        names.dedup();
        self.channels.insert(DIRTY_CHANNEL.into(), Channel::Dirty(names.into()));
    }

    /// Compare channel values without copying raster pixels or particle arrays.
    /// Shared immutable allocations are compared by identity.
    pub fn changed_channels(&self, input: Option<&Packet>) -> Vec<String> {
        let mut changed = Vec::new();
        for (name, value) in &self.channels {
            if name == DIRTY_CHANNEL { continue; }
            if !input.and_then(|packet| packet.channel(name)).is_some_and(|previous| value.same_data(previous) && self.channel_transform(name) == input.and_then(|packet| packet.channel_transform(name)) && self.object_transforms.get(name) == input.and_then(|packet| packet.object_transforms.get(name))) {
                changed.push(name.clone());
            }
        }
        if let Some(input) = input {
            for name in input.channels.keys() {
                if name != DIRTY_CHANNEL && !self.channels.contains_key(name) {
                    changed.push(name.clone());
                }
            }
        }
        changed.sort_unstable();
        changed.dedup();
        changed
    }

    pub fn bytes_estimate(&self) -> usize {
        self.channels.iter().map(|(name, channel)| {
            let content = match channel {
                Channel::Raster(raster) => raster.pixels.len().saturating_mul(std::mem::size_of::<Pixel>()),
                Channel::RasterInfo(info) => info.format.components.iter().map(String::len).sum::<usize>() + 128,
                Channel::NativeCurves(values) => values.iter().map(|file| file.curves.len().saturating_mul(1024).saturating_add(file.debris.len().saturating_mul(512))).sum(),
                Channel::Curves(values) => values.iter().map(|value| value.vertices.len().saturating_mul(std::mem::size_of::<composition_core::PolyVertex>() * 4) + value.name.len() + 128).sum(),
                Channel::Curve(value) => value.vertices.len().saturating_mul(std::mem::size_of::<composition_core::PolyVertex>() * 4) + value.name.len() + 128,
                Channel::Spline(value) => value.profile.points.len().saturating_mul(std::mem::size_of::<[f64; 2]>()) + 32,
                Channel::Ramp(value) => value.gradient.vertices.len().saturating_add(2).saturating_mul(std::mem::size_of::<composition_core::RampVertex>()) + 32,
                Channel::Static(value) => value.to_string().len(),
                Channel::Int2(_) => std::mem::size_of::<[i32; 2]>(),
                Channel::Point(_) => std::mem::size_of::<[f32; 2]>(),
                Channel::PointRgba { .. } => std::mem::size_of::<[f32; 6]>(),
                Channel::Matrix(_) => std::mem::size_of::<[[f32; 3]; 3]>(),
                Channel::Particles(value) => std::mem::size_of::<ParticleSystem>().saturating_add(value.name.len()).saturating_add(value.particles.len().saturating_mul(std::mem::size_of::<Particle>())).saturating_add(value.particles.iter().map(|particle| particle.name.len()).sum::<usize>()),
                Channel::Animated(value) => value.samples.iter().map(|(_, item)| item.to_string().len() + 4).sum(),
                Channel::Binary(value) => value.len(),
                Channel::Dirty(names) => names.iter().map(String::len).sum::<usize>(),
            };
            name.len().saturating_add(content)
        }).sum::<usize>().saturating_add(self.origins.iter().map(|(name, _)| name.len() + std::mem::size_of::<ChannelOrigin>()).sum::<usize>()).saturating_add(self.modifications.len().saturating_mul(std::mem::size_of::<ChannelModification>())).saturating_add(self.spatial_transforms.len().saturating_mul(std::mem::size_of::<Matrix3>() + 24)).saturating_add(self.object_transforms.values().map(|values| values.len().saturating_mul(std::mem::size_of::<Matrix3>() + 32)).sum::<usize>())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutputDescription {
    pub name: String,
    pub channels: Vec<ChannelDescription>,
}

pub fn raster_output(name: impl Into<String>, format: RasterFormat) -> OutputDescription {
    OutputDescription { name: name.into(), channels: vec![
        ChannelDescription { name: RASTER_CHANNEL.into(), contract: ChannelContract::Raster(format) },
        ChannelDescription { name: RASTER_INFO_CHANNEL.into(), contract: ChannelContract::RasterInfo },
        ChannelDescription { name: DIRTY_CHANNEL.into(), contract: ChannelContract::Dirty },
    ] }
}

pub fn size_value(size: [u32; 2]) -> Value {
    Value::Array(vec![Value::from(size[0]), Value::from(size[1])])
}

pub fn parse_size_value(value: &Value) -> Option<[u32; 2]> {
    let Value::Array(items) = value else { return None; };
    if items.len() != 2 { return None; }
    let width = items[0].as_u64().and_then(|v| u32::try_from(v).ok())?;
    let height = items[1].as_u64().and_then(|v| u32::try_from(v).ok())?;
    Some([width, height])
}

pub fn packet_size(packet: &Packet) -> Option<[u32; 2]> {
    if let Some(size) = packet.raster_info().and_then(|info| info.format.dimensions) { return Some(size); }
    match packet.channel(SIZE_CHANNEL) {
        Some(Channel::Int2([width, height])) if *width > 0 && *height > 0 => Some([*width as u32, *height as u32]),
        Some(Channel::Static(value)) => parse_size_value(value),
        _ => None,
    }
}

pub fn upsert_size_channel(packet: &mut Packet, size: [u32; 2]) -> Result<(), String> {
    let width = i32::try_from(size[0]).map_err(|_| "size width exceeds i32")?;
    let height = i32::try_from(size[1]).map_err(|_| "size height exceeds i32")?;
    if width <= 0 || height <= 0 { return Err("size dimensions must be positive".into()); }
    let channel = Channel::Int2([width, height]);
    match packet.channel(SIZE_CHANNEL) {
        Some(_) => {
            packet.channels.insert(SIZE_CHANNEL.into(), channel);
            Ok(())
        }
        None => packet.insert(SIZE_CHANNEL, channel),
    }
}

pub trait UpstreamRequests {
    fn input(&self, slot: usize, request: RenderRequest) -> Result<Arc<Packet>, String>;
    fn input_image(&self, slot: usize, request: RenderRequest) -> Result<Arc<Packet>, String> { self.input(slot,request) }
    fn input_curve_data(&self, slot: usize, request: RenderRequest) -> Result<Arc<Packet>, String> { self.input(slot, RenderRequest { region: Region { x: 0, y: 0, width: 1, height: 1 }, ..request }) }
    fn external(&self, node: NodeId, request: RenderRequest) -> Result<Option<Arc<Packet>>, String>;
    /// Metadata-only path, avoiding raster ROI/blocking when Curves output is requested.
    fn external_curves(&self, node: NodeId, request: RenderRequest) -> Result<Option<Arc<Vec<craft_nurbs::CurveFile>>>, String> {
        let packet = self.external(node, request)?;
        Ok(match packet.as_ref().and_then(|p| p.channel(NATIVE_CURVES_CHANNEL)) {
            Some(Channel::NativeCurves(values)) => Some(Arc::clone(values)),
            _ => None,
        })
    }

    fn input_output_description(&self, slot: usize) -> Result<Option<OutputDescription>, String>;
    fn context_node(&self, _request: RenderRequest) -> Result<ContextNode, String> { Err("Context is unavailable in this upstream adapter".into()) }
    fn generation(&self) -> u64 { 0 }
    fn project_canvas(&self) -> Option<[u32; 2]> { None }
}

pub trait NodeKernel: Send + Sync {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        node.outputs.iter().map(|port| OutputDescription { name: port.name.clone(), channels: Vec::new() }).collect()
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String>;

    fn output_raster_format(&self, _node: &Node, _inputs: &[Option<RasterFormat>], _project: [u32; 2], _frame: i32) -> Result<Option<RasterFormat>, String> { Ok(None) }

    fn invalidate(&self) {}
}

pub trait ExternalSource: Send + Sync {
    fn supports_parallel_roi(&self) -> bool { false }

    fn read(&self, node: NodeId, request: RenderRequest) -> Result<Option<Packet>, String>;
    /// Read independently of raster; useful for a curves-only external source.
    fn read_curves(&self, _node: NodeId, _frame: i32) -> Result<Option<Arc<Vec<craft_nurbs::CurveFile>>>, String> { Ok(None) }


    fn for_graph(&self, _graph: Arc<Graph>) -> Option<Arc<dyn ExternalSource>> { None }

    /// Whether the named reader can provide full authored native curve bundles.
    fn describe_native_curves(&self, _node: NodeId) -> Result<bool, String> { Ok(false) }

    fn describe_raster(&self, _node: NodeId) -> Result<Option<RasterFormat>, String> {
        Ok(None)
    }
}

pub struct EmptySource;

impl ExternalSource for EmptySource {
    fn supports_parallel_roi(&self) -> bool { true }
    fn read(&self, _node: NodeId, _request: RenderRequest) -> Result<Option<Packet>, String> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_geometry_channel_is_distinct_from_legacy_polygons() {
        let mut packet = Packet::new();
        packet.insert(NATIVE_CURVES_CHANNEL, Channel::NativeCurves(Arc::new(Vec::new()))).unwrap();
        assert!(matches!(packet.channel(NATIVE_CURVES_CHANNEL), Some(Channel::NativeCurves(items)) if items.is_empty()));
        assert_eq!(ChannelContract::NativeCurves.data_family(), Some("curve"));
    }

    #[test]
    fn named_channels_reject_duplicates_and_preserve_types() {
        let mut packet = Packet::new();
        packet.insert("RGBA", Channel::Raster(Raster::new(Region { x: 3, y: 7, width: 1, height: 1 }, vec![Pixel::from_straight([0.3, 0.2, 0.1, 1.0])]).unwrap())).unwrap();
        packet.insert("animation", Channel::Animated(Arc::new(AnimatedParameter::new(vec![(1, Value::from(0.1)), (7, Value::from(0.7))]).unwrap()))).unwrap();
        packet.insert("gain", Channel::Static(Value::from(1.5))).unwrap();
        assert!(packet.insert("gain", Channel::Static(Value::from(4))).is_err());
        assert!(packet.insert(" ", Channel::Static(Value::Null)).is_err());
        assert!(matches!(packet.channel("RGBA"), Some(Channel::Raster(_))));
        match packet.channel("animation").unwrap() {
            Channel::Animated(track) => assert_eq!(track.sample_hold(4), &Value::from(0.1)),
            _ => panic!("expected animated channel"),
        }
    }

    #[test]
    fn raster_info_tracks_dimensions_precision_and_optional_ndc() {
        let mut packet = Packet::new();
        let format = RasterFormat::rgba32f(Some([4096, 2048]));
        let mut info = RasterInfo::new(format, [4096, 2048]).unwrap();
        assert_eq!(info.format.pixel_aspect_ratio, Some(1.0));
        assert_eq!(info.channel_count, 4);
        assert_eq!(info.format.components.len(), 4);
        info.ndc_bounds = Some([0.25, 0.0, 0.75, 1.0]);
        packet.set_raster_info(info.clone()).unwrap();
        assert_eq!(packet.raster_info(), Some(&info));
        assert_eq!(packet_size(&packet), Some([4096, 2048]));
        info.ndc_bounds = Some([0.75, 0.0, 0.25, 1.0]);
        assert!(packet.set_raster_info(info).is_err());
    }

    #[test]
    fn read_raster_contract_preserves_source_precision() {
        let mut format = RasterFormat::rgba32f(Some([2048, 1152]));
        format.source_sample_format = Some(SampleFormat::Unsigned12);
        format.pixel_aspect_ratio = Some(1.0);
        format.color_space = Some("linear".into());
        format.validate().unwrap();
        assert_eq!(format.sample_format.bits_per_component(), 32);
        assert_eq!(format.source_sample_format.unwrap().bits_per_component(), 12);
        let output = raster_output("raster", format.clone());
        assert_eq!(output.name, "raster");
        assert_eq!(output.channels[0].name, RASTER_CHANNEL);
        assert_eq!(output.channels[0].contract, ChannelContract::Raster(format));
    }

    #[test]
    fn unknown_source_dimensions_are_not_invented() {
        let output = raster_output("raster", RasterFormat::rgba32f(None));
        assert!(matches!(&output.channels[0].contract, ChannelContract::Raster(RasterFormat { dimensions: None, .. })));
        assert!(RasterFormat::rgba32f(Some([0, 12])).validate().is_err());
    }

    #[test]
    fn size_is_a_typed_int2_channel_with_legacy_static_compatibility() {
        let mut packet = Packet::new();
        upsert_size_channel(&mut packet, [1920, 1080]).unwrap();
        assert!(matches!(packet.channel(SIZE_CHANNEL), Some(Channel::Int2([1920, 1080]))));
        assert_eq!(packet_size(&packet), Some([1920, 1080]));
        assert_eq!(raster_output("out", RasterFormat::rgba32f(None)).channels[1].contract, ChannelContract::RasterInfo);
        assert_eq!(raster_output("out", RasterFormat::rgba32f(None)).channels[2].contract, ChannelContract::Dirty);
        assert!(raster_output("out", RasterFormat::rgba32f(None)).channels.iter().all(|channel| channel.name != SIZE_CHANNEL));
        let mut legacy = Packet::new();
        legacy.insert(SIZE_CHANNEL, Channel::Static(size_value([1280, 720]))).unwrap();
        assert_eq!(packet_size(&legacy), Some([1280, 720]));
        assert!(upsert_size_channel(&mut legacy, [0, 1]).is_err());
    }

    #[test]
    fn dirty_lists_modified_channel_names_and_keeps_stamp_internal() {
        let stamp = DirtyStamp::now(12);
        let mut packet = Packet::new();
        packet.insert("raster", Channel::Static(Value::Null)).unwrap();
        packet.set_dirty(stamp);
        packet.set_dirty_channels(vec!["raster".into(), "particles".into(), "raster".into()]);
        assert_eq!(packet.dirty(), Some(stamp));
        assert_eq!(packet.dirty_channels().unwrap(), &["particles", "raster"]);
        assert!(matches!(packet.channel(DIRTY_CHANNEL), Some(Channel::Dirty(_))));
        assert!(packet.insert(DIRTY_CHANNEL, Channel::Static(Value::Null)).is_err());
    }

    #[test]
    fn dirty_detection_uses_shared_raster_identity_without_copying_pixels() {
        let region = Region { x: 0, y: 0, width: 2, height: 1 };
        let raster = Raster::new(region, vec![Pixel { rgba: [0.1; 4] }; 2]).unwrap();
        let mut input = Packet::new();
        input.insert("beauty", Channel::Raster(raster.clone())).unwrap();
        input.insert("mask", Channel::Raster(raster)).unwrap();
        input.insert("point", Channel::Point([5.0, 7.0])).unwrap();
        let mut output = input.clone();
        output.upsert("mask", Channel::Raster(Raster::new(region, vec![Pixel { rgba: [0.2; 4] }; 2]).unwrap())).unwrap();
        assert_eq!(output.changed_channels(Some(&input)), vec!["mask"]);
        output.upsert("point", Channel::Point([3.0, 4.0])).unwrap();
        assert_eq!(output.changed_channels(Some(&input)), vec!["mask", "point"]);
        assert_eq!(input.changed_channels(Some(&input)), Vec::<String>::new());
    }

    #[test]
    fn expanded_roi_is_clipped_to_canvas() {
        let region = Region { x: 3, y: 4, width: 2, height: 3 };
        assert_eq!(region.expand(5, (12, 8)), Region { x: 0, y: 0, width: 10, height: 8 });
    }
}

pub trait ExternalSink: Send + Sync {
    fn begin_frame(&self, _node: NodeId, _frame: i32) -> Result<(), String> { Ok(()) }
    fn abort_frame(&self, _node: NodeId, _frame: i32) {}

    fn write(&self, node: NodeId, request: RenderRequest, packet: &Packet) -> Result<(), String>;
}

/// A display-only endpoint. Viewer has no graph outputs and never writes files.
/// The host may upload each raster ROI to a GPU texture or update a CPU preview.
pub trait ViewerSink: Send + Sync {
    fn present(&self, node: NodeId, request: RenderRequest, raster: &Raster) -> Result<(), String>;
}

#[cfg(test)]
mod spatial_packet_contract_tests {
    use super::*;

    #[test]
    fn named_points_matrices_and_passthrough_are_typed() {
        let mut source = Packet::new();
        source.insert("corner", Channel::Point([0.25, 0.75])).unwrap();
        source.insert("pose", Channel::Matrix([[1.0, 0.0, 20.0], [0.0, 1.0, 30.0], [0.0, 0.0, 1.0]])).unwrap();
        source.insert("opaque", Channel::Static(serde_json::json!([5.0, 6.0]))).unwrap();
        let mut downstream = Packet::new();
        downstream.inherit_spatial(&source).unwrap();
        assert_eq!(downstream.point("corner"), Some([0.25, 0.75]));
        assert_eq!(downstream.matrix("pose").unwrap()[1][2], 30.0);
        assert!(downstream.point("opaque").is_none());
        assert!(downstream.channel("opaque").is_none());
        assert!(downstream.insert("invalid", Channel::Point([f32::NAN, 0.0])).is_err());
        assert!(source.insert("invalid", Channel::Matrix([[f32::INFINITY; 3]; 3])).is_err());
    }
}

#[cfg(test)]
mod particle_packet_tests {
    use super::*;

    #[test]
    fn particles_are_validated_and_counted() {
        let mut system = ParticleSystem::empty("System");
        system.particles.push(Particle { mass: 1.0, id: 7, name: "Spark".into(), position: [1.0, 2.0], velocity: [3.0, 4.0], acceleration: [0.0, 0.1], size: 5.0, age: 1.0, born: 4.0, lifetime: 48.0, color: [1.0, 0.5, 0.0, 1.0] });
        let mut packet = Packet::new();
        packet.set_particles(Arc::new(system.clone())).unwrap();
        assert_eq!(packet.particles(), Some(&system));
        assert!(packet.bytes_estimate() >= std::mem::size_of::<Particle>());
        let mut restored = Packet::new();
        restored.inherit_spatial(&packet).unwrap();
        assert_eq!(restored.particles(), packet.particles());
        system.particles.push(system.particles[0].clone());
        assert!(system.validate().is_err());
    }

    #[test]
    fn creation_metadata_tracks_frame_timeline_and_instant_without_copying_raster_pixels() {
        let mut source = Packet::new();
        let image = Raster::new(Region { x: 0, y: 0, width: 1, height: 1 }, vec![Pixel { rgba: [0.1, 0.2, 0.3, 0.4] }]).unwrap();
        let shared = Arc::clone(&image.pixels);
        source.insert("beauty", Channel::Raster(image)).unwrap();
        let created = ChannelOrigin { creator_node: 7, frame: 31, composition_time_seconds: 1.25, created_unix_ns: 1234567890 };
        source.set_channel_origin("beauty", created.clone()).unwrap();
        let mut forwarded = source.clone();
        forwarded.insert("depth", Channel::Static(Value::from(3))).unwrap();
        assert_eq!(forwarded.channel_origin("beauty"), Some(&created));
        assert!(forwarded.channel_origin("depth").is_none());
        assert!(Arc::ptr_eq(&forwarded.raster("beauty").unwrap().pixels, &shared));
        forwarded.upsert("beauty", Channel::Raster(Raster::new(Region { x: 0, y: 0, width: 1, height: 1 }, vec![Pixel { rgba: [0.9; 4] }]).unwrap())).unwrap();
        assert_eq!(forwarded.channel_origin("beauty"), Some(&created));
    }

}
