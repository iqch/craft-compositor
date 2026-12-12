use super::*;
use composition_core::{AlphaMultiplyMode, ContextNode, FitBorderMode, InterpolationMode, Matrix3, MergeOperation, matrix_from_basis, matrix_multiply, matrix_inverse, matrix_point, four_points_matrix, pan_matrix, mask_value, grade_pixel_masked, color_correct_pixel_masked, merge_pixel, channel_math_pixel, raster_mix_pixel};

const CLEAR: Pixel = Pixel { rgba: [0.0;4] };
const BATCH: usize = 4096;
type Coord = [f32;2];

#[derive(Clone)]
struct Plan {
    size: [u32;2],
    active: bool,
    kind: Arc<Kind>,
}

#[derive(Clone)]
enum Kind {
    Leaf(NodeId,usize),
    Constant(Pixel),
    Spatial(Option<Matrix3>, Box<Plan>),
    Crop([f32;4], Box<Plan>),
    Color(NodeOp, Vec<Option<Plan>>),
    Blur(f32, Box<Plan>),
}

impl Plan {
    fn new(size: [u32;2], active: bool, kind: Kind) -> Self { Self { size,active,kind:Arc::new(kind) } }
    fn output_crop(&self) -> Option<[u32;4]> {
        match self.kind.as_ref() {
            Kind::Crop(bounds,input) => {
                let mut b = bounds.map(|v| v as u32);
                if let Some(previous) = input.output_crop() {
                    b = [b[0].max(previous[0]),b[1].max(previous[1]),b[2].min(previous[2]),b[3].min(previous[3])];
                }
                clip_crop(b,self.size)
            }
            Kind::Color(NodeOp::Exposure{..} | NodeOp::Invert | NodeOp::Grade{..} | NodeOp::ColorCorrect{..} | NodeOp::AlphaMult{..},children) => {
                children.first().and_then(Option::as_ref).and_then(Plan::output_crop).and_then(|b|clip_crop(b,self.size))
            }
            Kind::Blur(radius,input) if *radius == 0.0 => input.output_crop(),
            Kind::Spatial(Some(inverse),input) => {
                let crop = input.output_crop()?;
                transform_crop(crop,matrix_inverse(*inverse)?,self.size)
            }
            _ => None,
        }
    }
    fn spatial(input: Plan, forward: Matrix3) -> Self {
        let inverse=matrix_inverse(forward);
        if let Kind::Spatial(previous,base)=input.kind.as_ref() {
            let combined=previous.and_then(|a|inverse.map(|b|matrix_multiply(a,b)));
            return Self::new(input.size,true,Kind::Spatial(combined,base.clone()));
        }
        Self::new(input.size,true,Kind::Spatial(inverse,Box::new(input)))
    }
}

fn clip_crop(b:[u32;4],size:[u32;2])->Option<[u32;4]> {
    let b=[b[0].min(size[0]),b[1].min(size[1]),b[2].min(size[0]),b[3].min(size[1])];
    (b[0]<b[2] && b[1]<b[3]).then_some(b)
}

fn transform_crop(b:[u32;4],matrix:Matrix3,size:[u32;2])->Option<[u32;4]> {
    let corners=[[b[0] as f32,b[1] as f32],[b[2] as f32,b[1] as f32],[b[2] as f32,b[3] as f32],[b[0] as f32,b[3] as f32]];
    let w=corners.map(|p|matrix[2][0]*p[0]+matrix[2][1]*p[1]+matrix[2][2]);
    if !w.iter().all(|v|v.is_finite() && *v>0.0) && !w.iter().all(|v|v.is_finite() && *v<0.0) { return None; }
    let mut bounds=[f32::INFINITY,f32::INFINITY,f32::NEG_INFINITY,f32::NEG_INFINITY];
    for corner in corners {
        let p=matrix_point(matrix,corner)?;
        bounds=[bounds[0].min(p[0]),bounds[1].min(p[1]),bounds[2].max(p[0]),bounds[3].max(p[1])];
    }
    clip_crop([bounds[0].floor() as u32,bounds[1].floor() as u32,bounds[2].ceil() as u32,bounds[3].ceil() as u32],size)
}

fn resize_crop(b:[u32;4],source:[u32;2],target:[u32;2])->Option<[u32;4]> {
    if source.contains(&0) { return None; }
    let floor=|v:u32,axis:usize| (u64::from(v)*u64::from(target[axis])/u64::from(source[axis])) as u32;
    let ceil=|v:u32,axis:usize| (u64::from(v)*u64::from(target[axis])).div_ceil(u64::from(source[axis])) as u32;
    clip_crop([floor(b[0],0),floor(b[1],1),ceil(b[2],0),ceil(b[3],1)],target)
}

struct Builder<'a> {
    executor: &'a PacketExecutor,
    context: ContextNode,
    frame: i32,
    generation: u64,
    project: [u32;2],
    memo: RefCell<HashMap<(Vec<NodeId>,NodeId,usize),Option<Plan>>>,
}

impl Builder<'_> {
    fn build(&self, graph: &Graph, node: NodeId, output: usize, bindings: Option<&[Option<Plan>]>, scope: &[NodeId], depth: usize) -> Result<Option<Plan>,String> {
        let key=(scope.to_vec(),node,output);
        if let Some(hit)=self.memo.borrow().get(&key) {return Ok(hit.clone());}
        let result=self.build_inner(graph,node,output,bindings,scope,depth)?;
        self.memo.borrow_mut().insert(key,result.clone());
        Ok(result)
    }
    fn build_inner(&self, graph: &Graph, node: NodeId, output: usize, bindings: Option<&[Option<Plan>]>, scope:&[NodeId], depth: usize) -> Result<Option<Plan>,String> {
        if depth > 256 { return Err("deferred graph exceeds maximum depth".into()); }
        let instance = graph.node(node).ok_or_else(|| format!("missing node {node}"))?;
        let root = bindings.is_none();
        let op = graph.resolved_operation(node,self.frame,&self.context)?;
        let input = |slot: usize| -> Result<Option<Plan>,String> {
            let Some(id) = instance.inputs.get(slot).copied().flatten() else { return Ok(None); };
            self.build(graph,id,instance.input_outputs.get(slot).copied().unwrap_or(0),bindings,scope,depth+1)
        };
        let leaf = || -> Result<Option<Plan>,String> {
            if !root { return Ok(None); }
            Ok(self.executor.native_raster_size(node,output).ok().map(|size| Plan::new(size,false,Kind::Leaf(node,output))))
        };
        if instance.disabled { return if output == 0 { input(0) } else { leaf() }; }
        if let NodeOp::ContainerInput { index } = &op {
            if let Some(inputs)=bindings { return Ok(inputs.get(*index).cloned().flatten()); }
        }
        if let NodeOp::Container { content, .. } = &op {
            let inner = Graph::from_container_content(content).map_err(|e| e.to_string())?;
            let mut inputs = Vec::new();
            for slot in 0..instance.inputs.len() {
                let plan = input(slot)?;
                if plan.is_none() && instance.inputs[slot].is_some() { return leaf(); }
                inputs.push(plan.or_else(|| Some(Plan::new(self.project,false,Kind::Constant(CLEAR)))));
            }
            let endpoint = inner.nodes().iter().find(|n| matches!(n.op,NodeOp::ContainerOutput { index } if index == output)).ok_or("Container has no requested internal output")?;
            let mut nested=scope.to_vec();nested.push(node);
            if let Some(plan) = self.build(&inner,endpoint.id,0,Some(&inputs),&nested,depth+1)? { return Ok(Some(plan)); }
            return leaf();
        }
        if output != 0 { return leaf(); }
        match &op {
            NodeOp::Solid { rgba } => Ok(Some(Plan::new(self.project,false,Kind::Constant(Pixel::from_straight(*rgba))))),
            NodeOp::Background { rgba,width,height } if instance.inputs.first().copied().flatten().is_none() => Ok(Some(Plan::new([*width,*height],false,Kind::Constant(Pixel::from_straight(*rgba))))),
            NodeOp::Output | NodeOp::ContainerOutput { .. } | NodeOp::Placeholder { .. } | NodeOp::Point { .. } => if let Some(p)=input(0)? { Ok(Some(p)) } else { leaf() },
            NodeOp::DataFilter { excluded } if !excluded.iter().any(|s|s==RASTER_CHANNEL || s=="RGBA") => input(0),
            NodeOp::Pan { zoom_origin,zoom,zoom_neutral,move_by,targets } => {
                let Some(p)=input(0)? else { return leaf(); };
                Ok(Some(if targets.raster && targets.named(RASTER_CHANNEL) { Plan::spatial(p,pan_matrix(*zoom_origin,*zoom-*zoom_neutral,*move_by)) } else { p }))
            }
            NodeOp::Transform { basis,targets,.. } => {
                let Some(p)=input(0)? else { return leaf(); };
                let size=p.size;
                Ok(Some(if targets.raster && targets.named(RASTER_CHANNEL) { Plan::spatial(p,matrix_from_basis(*basis,size)) } else { p }))
            }
            NodeOp::FourPoints { corners,corner_names } => {
                let Some(p)=input(0)? else { return leaf(); };
                let size=p.size;
                let mut resolved=*corners;
                if corner_names.iter().any(|s| !s.is_empty()) {
                    if !root { return Ok(None); }
                    let id=instance.inputs[0].ok_or("4Points has no input")?;
                    let request=RenderRequest { region:Region{x:0,y:0,width:1,height:1},frame:self.frame,canvas:(size[0],size[1]) };
                    let data=self.executor.evaluate(id,instance.input_outputs[0],request,self.generation)?;
                    for i in 0..4 { let name=&corner_names[i]; if !name.is_empty() {
                        if let Some(pt)=data.point(name).and_then(|p| matrix_point(data.channel_transform(name)?,p)).map(|v| [v[0]/size[0] as f32,v[1]/size[1] as f32]).filter(|v| v.iter().all(|x| x.is_finite() && x.abs()<=64.0)) { resolved[i]=pt; }
                    } }
                }
                let m=four_points_matrix(resolved,size).ok_or("4Points requires a non-degenerate quadrilateral")?;
                Ok(Some(Plan::spatial(p,m)))
            }
            NodeOp::Flip { horizontal,vertical } => {
                let Some(p)=input(0)? else { return leaf(); };
                let [w,h]=p.size.map(|v| v as f32);
                Ok(Some(Plan::spatial(p,[[if *horizontal {-1.0} else {1.0},0.0,if *horizontal {w} else {0.0}],[0.0,if *vertical {-1.0} else {1.0},if *vertical {h} else {0.0}],[0.0,0.0,1.0]])))
            }
            NodeOp::Crop { x,y,width,height } => {
                let Some(p)=input(0)? else { return leaf(); };
                let [w,h]=p.size;
                let bounds=[*x as f32,*y as f32,if *width==0 {w} else {x.saturating_add(*width).min(w)} as f32,if *height==0 {h} else {y.saturating_add(*height).min(h)} as f32];
                if bounds[0]>=bounds[2] || bounds[1]>=bounds[3] { return Err(format!("Crop {node} is outside its {w}x{h} raster")); }
                if let Some(b)=p.output_crop() {
                    if bounds[0].max(b[0] as f32)>=bounds[2].min(b[2] as f32) || bounds[1].max(b[1] as f32)>=bounds[3].min(b[3] as f32) { return Err(format!("Crop {node} has no overlap with upstream crop")); }
                }
                Ok(Some(Plan::new(p.size,p.active,Kind::Crop(bounds,Box::new(p)))))
            }
            NodeOp::Blur { radius } => {
                let Some(p)=input(0)? else { return leaf(); };
                Ok(Some(Plan::new(p.size,true,Kind::Blur(*radius,Box::new(p)))))
            }
            NodeOp::Fit { mode:FitMode::Fill,border:FitBorderMode::Color,bgcolor,interpolation:InterpolationMode::Bilinear,width,height,.. } if *bgcolor == [0.0;4] => {
                let Some(p)=input(0)? else { return leaf(); };
                let size=if let Some(q)=input(1)? { q.size } else if instance.inputs.get(1).copied().flatten().is_some() { return leaf(); } else { [*width,*height] };
                if size.contains(&0) { return Err("Fit has zero output size".into()); }
                let [w,h]=p.size.map(|v| v as f32);
                let forward=[[size[0] as f32/w,0.0,0.0],[0.0,size[1] as f32/h,0.0],[0.0,0.0,1.0]];
                let active=p.active;let mut plan=Plan::spatial(p,forward); plan.size=size;plan.active=active;
                Ok(Some(plan))
            }
            NodeOp::Exposure { .. } | NodeOp::Invert | NodeOp::Grade { .. } | NodeOp::ColorCorrect { .. } | NodeOp::ChannelShuffle { .. } | NodeOp::AlphaMult { .. } | NodeOp::ChannelMath { .. } | NodeOp::RasterMix { .. } | NodeOp::Over | NodeOp::Merge { .. } => {
                if matches!(&op,NodeOp::Merge { operation:MergeOperation::Transient,.. }) { return leaf(); }
                let mut children=Vec::new();
                for slot in 0..instance.inputs.len() {
                    let p=input(slot)?;
                    if p.is_none() && instance.inputs[slot].is_some() { return leaf(); }
                    children.push(p);
                }
                let selected=match &op { NodeOp::Merge {format_source,swap,..} => format_source.input_index() ^ (*swap as usize),NodeOp::Over=>1,_=>0 };
                let Some(size)=children.get(selected).and_then(|p|p.as_ref()).or_else(||children.iter().flatten().next()).map(|p|p.size) else { return leaf(); };
                let active=children.iter().flatten().any(|p|p.active);
                Ok(Some(Plan::new(size,active,Kind::Color(op,children))))
            }
            _=>leaf(),
        }
    }
}

struct Sampler<'a> { executor: &'a PacketExecutor, frame:i32, generation:u64, interpolation:InterpolationMode }

fn valid(p:Coord)->bool { p.iter().all(|v|v.is_finite() && v.abs()<1.0e8) }
fn inside(p:Coord,b:[f32;4])->bool { valid(p) && p[0]>=b[0] && p[1]>=b[1] && p[0]<b[2] && p[1]<b[3] }
fn cubic(x:f32)->f32 { let x=x.abs(); if x<1.0 {1.5*x*x*x-2.5*x*x+1.0} else if x<2.0 {-0.5*x*x*x+2.5*x*x-4.0*x+2.0} else {0.0} }
fn taps(value:f32,mode:InterpolationMode)->[(i32,f32);4] {
    let x=value-0.5; let a=x.floor() as i32; let f=x-a as f32;
    match mode { InterpolationMode::NearestPoint=>[(x.round() as i32,1.0),(0,0.0),(0,0.0),(0,0.0)],InterpolationMode::Bilinear=>[(a,1.0-f),(a+1,f),(0,0.0),(0,0.0)],InterpolationMode::Bicubic=>std::array::from_fn(|i|{let n=a+i as i32-1;(n,cubic(x-n as f32))}) }
}
fn add(out:&mut Pixel,p:Pixel,w:f32) { for c in 0..4 {out.rgba[c]+=p.rgba[c]*w;} }
fn raster_sample(raster:&Raster, p:Coord, crop:Option<[u32;4]>,mode:InterpolationMode)->Pixel {
    if !valid(p) {return CLEAR;}
    let mut result=CLEAR;
    for (y,wy) in taps(p[1],mode) { for (x,wx) in taps(p[0],mode) {
        if wx==0.0 || wy==0.0 || x<0 || y<0 {continue;} let (x,y)=(x as u32,y as u32);
        if crop.is_some_and(|b| x<b[0] || y<b[1] || x>=b[2] || y>=b[3]) || x<raster.region.x || y<raster.region.y || x>=raster.region.x+raster.region.width || y>=raster.region.y+raster.region.height {continue;}
        add(&mut result,raster.pixels[((y-raster.region.y)*raster.region.width+x-raster.region.x) as usize],wx*wy);
    } }
    result
}

impl Sampler<'_> {
    fn sample(&self,plan:&Plan,points:&[Coord])->Result<Vec<Pixel>,String> {
        if self.executor.generation.load(Ordering::Acquire)!=self.generation {return Err("render invalidated while sampling".into());}
        if points.len()>BATCH { let mut result=Vec::with_capacity(points.len()); for chunk in points.chunks(BATCH) {result.extend(self.sample(plan,chunk)?);} return Ok(result); }
        match plan.kind.as_ref() {
            Kind::Leaf(node,port)=>self.leaf(*node,*port,plan.size,points),
            Kind::Constant(pixel)=>Ok(points.iter().map(|p| if inside(*p,[0.0,0.0,plan.size[0] as f32,plan.size[1] as f32]) {*pixel} else {CLEAR}).collect()),
            Kind::Spatial(inverse,input)=>{
                let Some(m)=inverse else {return Ok(vec![CLEAR;points.len()]);};
                let mapped:Vec<_>=points.iter().map(|p| matrix_point(*m,*p).unwrap_or([f32::NAN;2])).collect();
                self.sample(input,&mapped)
            }
            Kind::Crop(bounds,input)=>{let mut result=self.sample(input,points)?;for (p,c) in points.iter().zip(&mut result) {if !inside(*p,*bounds) {*c=CLEAR;}} Ok(result)}
            Kind::Color(op,children)=>{let mut result=self.color(op,children,points)?;for (p,c) in points.iter().zip(&mut result) {if !valid(*p) {*c=CLEAR;}}Ok(result)},
            Kind::Blur(radius,input)=>{
                if *radius==0.0 {return self.sample(input,points);}
                let n=radius.ceil() as i32; let sigma=(*radius/3.0).max(0.1);
                let mut weights:Vec<f32>=(-n..=n).map(|i|(-0.5*(i as f32/sigma).powi(2)).exp()).collect();let total: f32=weights.iter().sum();for w in &mut weights {*w/=total;}
                self.blur_axis(points,1,&weights,|p| self.blur_axis(p,0,&weights,|q|self.sample(input,q)))
            }
        }
    }
    fn blur_axis(&self,points:&[Coord],axis:usize,weights:&[f32],sample:impl Fn(&[Coord])->Result<Vec<Pixel>,String>)->Result<Vec<Pixel>,String> {
        let mut out=Vec::with_capacity(points.len());
        for chunk in points.chunks(BATCH) {
            let mut unique=HashMap::new();let mut coords=Vec::new();let mut indices=Vec::with_capacity(chunk.len()*weights.len());
            for p in chunk {for i in 0..weights.len() {let mut q=*p;q[axis]+=i as f32-(weights.len()/2) as f32;let key=(q[0].to_bits(),q[1].to_bits());let index=*unique.entry(key).or_insert_with(||{let index=coords.len();coords.push(q);index});indices.push(index);}}
            let sampled=sample(&coords)?;
            for ids in indices.chunks(weights.len()) {let mut pixel=CLEAR;for (&i,&w) in ids.iter().zip(weights) {add(&mut pixel,sampled[i],w);}out.push(pixel);}
        }
        Ok(out)
    }
    /// Raster fallback for the legacy PolyCurve kernel. Request fixed source tiles
    /// (with a filter halo), not a new tight rectangle for every coordinate batch.
    fn curve_leaf(&self,node:NodeId,port:usize,size:[u32;2],points:&[Coord])->Result<Vec<Pixel>,String> {
        const TILE:u32=512;
        const HALO:u32=2;
        let mut groups: std::collections::BTreeMap<(u32,u32),Vec<usize>>=std::collections::BTreeMap::new();
        let mut result=vec![CLEAR;points.len()];
        if size.contains(&0) {return Ok(result);}
        for (i,p) in points.iter().copied().enumerate() {
            if !valid(p) || p[0]< -2.0 || p[1]< -2.0 || p[0]>=size[0] as f32+2.0 || p[1]>=size[1] as f32+2.0 {continue;}
            let x=(p[0].floor().max(0.0) as u32).min(size[0]-1)/TILE*TILE;
            let y=(p[1].floor().max(0.0) as u32).min(size[1]-1)/TILE*TILE;
            groups.entry((x,y)).or_default().push(i);
        }
        for ((x,y),ids) in groups {
            let left=x.saturating_sub(HALO);let top=y.saturating_sub(HALO);
            let right=x.saturating_add(TILE+HALO).min(size[0]);let bottom=y.saturating_add(TILE+HALO).min(size[1]);
            let region=Region{x:left,y:top,width:right-left,height:bottom-top};
            let request=RenderRequest{region,frame:self.frame,canvas:(size[0],size[1])};
            let packet=self.executor.evaluate(node,port,request,self.generation)?;
            let name=if packet.channel(RASTER_CHANNEL).is_some(){RASTER_CHANNEL}else{"RGBA"};
            let matrix=packet.channel_transform(name).ok_or("PolyCurve has no raster")?;
            if matrix!=composition_node_api::IDENTITY_MATRIX {
                let full=Region{x:0,y:0,width:size[0],height:size[1]};
                let raw=self.executor.evaluate(node,port,RenderRequest{region:full,..request},self.generation)?;
                let raster=raw.raster(name)?;let crop=raw.raster_info().and_then(|i|i.crop_bounds);
                let Some(inverse)=matrix_inverse(matrix) else {return Ok(vec![CLEAR;points.len()]);};
                return Ok(points.iter().map(|p|raster_sample(raster,matrix_point(inverse,*p).unwrap_or([f32::NAN;2]),crop,self.interpolation)).collect());
            }
            let raster=packet.raster(name)?;let crop=packet.raster_info().and_then(|i|i.crop_bounds);
            for i in ids {result[i]=raster_sample(raster,points[i],crop,self.interpolation);}
        }
        Ok(result)
    }
    fn leaf(&self,node:NodeId,port:usize,size:[u32;2],points:&[Coord])->Result<Vec<Pixel>,String> {
        if self.executor.prepared.graph.node(node).is_some_and(|n|!n.disabled && matches!(&n.op,NodeOp::PolyCurve{..})) {
            return self.curve_leaf(node,port,size,points);
        }
        let mut bounds:Option<[u32;4]>=None;
        for p in points.iter().copied().filter(|p|valid(*p)) {
            for (x,wx) in taps(p[0],self.interpolation) {for (y,wy) in taps(p[1],self.interpolation) {
                if wx==0.0 || wy==0.0 || x<0 || y<0 || x>=size[0] as i32 || y>=size[1] as i32 {continue;}
                let (x,y)=(x as u32,y as u32);bounds=Some(match bounds {Some(b)=>[b[0].min(x),b[1].min(y),b[2].max(x+1),b[3].max(y+1)],None=>[x,y,x+1,y+1]});
            }}
        }
        let full=Region{x:0,y:0,width:size[0],height:size[1]};
        let legacy=self.executor.prepared.graph.node(node).ok_or("missing leaf")?;
        let full_required=matches!(&legacy.op,NodeOp::Ofx{..}|NodeOp::Push{..}|NodeOp::Pull{..}|NodeOp::Container{..}|NodeOp::DataFilter{..}|NodeOp::DataMerge{..}|NodeOp::Point{..}|NodeOp::Merge{operation:MergeOperation::Transient,..});
        let region=if full_required {full} else if let Some(b)=bounds {Region{x:b[0],y:b[1],width:b[2]-b[0],height:b[3]-b[1]}} else {return Ok(vec![CLEAR;points.len()]);};
        let request=RenderRequest{region,frame:self.frame,canvas:(size[0],size[1])};
        let mut packet=self.executor.evaluate(node,port,request,self.generation)?;
        let name=if packet.channel(RASTER_CHANNEL).is_some(){RASTER_CHANNEL}else{"RGBA"};
        let Some(matrix)=packet.channel_transform(name) else {return Err(format!("node {node} has no raster"));};
        let inverse=if matrix==composition_node_api::IDENTITY_MATRIX {None} else {
            if region!=full {packet=self.executor.evaluate(node,port,RenderRequest{region:full,..request},self.generation)?;}
            let Some(m)=matrix_inverse(matrix) else {return Ok(vec![CLEAR;points.len()]);};Some(m)
        };
        let raster=packet.raster(name)?;let crop=packet.raster_info().and_then(|i|i.crop_bounds);
        Ok(points.iter().map(|p|raster_sample(raster,inverse.map_or(*p,|m|matrix_point(m,*p).unwrap_or([f32::NAN;2])),crop,self.interpolation)).collect())
    }
    fn color(&self,op:&NodeOp,children:&[Option<Plan>],points:&[Coord])->Result<Vec<Pixel>,String> {
        let child=|slot:usize| children.get(slot).and_then(|p|p.as_ref());
        let get=|slot:usize| ->Result<Vec<Pixel>,String> {if let Some(p)=child(slot){self.sample(p,points)}else{Ok(vec![CLEAR;points.len()])}};
        if let NodeOp::Merge {operation,mix,swap,..}=op {return self.merge(children,points,*operation,*mix,*swap);}
        if matches!(op,NodeOp::Over) {return self.merge(children,points,MergeOperation::Over,1.0,false);}
        let a=get(0)?;
        let result=match op {
            NodeOp::Exposure {stops}=>{let gain=2.0_f32.powf(*stops);a.into_iter().map(|p|{let [r,g,b,a]=p.rgba;Pixel{rgba:[r*gain,g*gain,b*gain,a]}}).collect()},
            NodeOp::Invert=>a.into_iter().map(|p|{let [r,g,b,a]=p.rgba;Pixel{rgba:[a-r,a-g,a-b,a]}}).collect(),
            NodeOp::Grade {mask_channel,mask_invert,..}|NodeOp::ColorCorrect {mask_channel,mask_invert,..}=>{
                let mask=if child(1).is_some(){Some(get(1)?)}else{None};
                a.into_iter().enumerate().map(|(i,p)|{let w=mask.as_ref().map_or(1.0,|m|mask_value(m[i],*mask_channel,*mask_invert));if matches!(op,NodeOp::Grade{..}){grade_pixel_masked(p,op,w)}else{color_correct_pixel_masked(p,op,w)}}).collect()
            },
            NodeOp::ChannelMath {mask_channel,mask_invert,..}|NodeOp::RasterMix {mask_channel,mask_invert,mix:_,..}=>{
                let b=get(1)?;let mask=if child(2).is_some(){Some(get(2)?)}else{None};
                a.into_iter().zip(b).enumerate().map(|(i,(a,b))|{let w=mask.as_ref().map_or(1.0,|m|mask_value(m[i],*mask_channel,*mask_invert));match op {NodeOp::ChannelMath{modes,..}=>channel_math_pixel(a,b,*modes,w),NodeOp::RasterMix{mix,..}=>raster_mix_pixel(a,b,*mix,w),_=>unreachable!()}}).collect()
            },
            NodeOp::ChannelShuffle {shuffle}=>a.into_iter().map(|p|{let src=p.straight();let s=shuffle.as_bytes();let rgba=std::array::from_fn(|i|{let c=if s.len()==1 {if i==3 {b'1'}else{s[0]}}else{s.get(i).copied().unwrap_or(if i==3{b'1'}else{b'0'})};match c {b'R'=>src[0],b'G'=>src[1],b'B'=>src[2],b'A'=>src[3],b'1'=>1.0,_=>0.0}});Pixel::from_straight(rgba)}).collect(),
            NodeOp::AlphaMult {mode}=>a.into_iter().map(|p|{let mut rgba=p.rgba;let alpha=rgba[3];let scale=if *mode==AlphaMultiplyMode::Premultiply {alpha}else if alpha.abs()>1e-8 {1.0/alpha}else{0.0};for c in &mut rgba[..3] {*c*=scale;}Pixel{rgba}}).collect(),
            _=>return Err("unsupported deferred color operation".into()),
        };
        Ok(result)
    }
    fn merge(&self,children:&[Option<Plan>],points:&[Coord],op:MergeOperation,mix:f32,swap:bool)->Result<Vec<Pixel>,String> {
        let child=|i:usize|children.get(i^swap as usize).and_then(|p|p.as_ref());
        let a=if let Some(p)=child(0){self.sample(p,points)?}else{vec![CLEAR;points.len()]};
        let mut b=vec![CLEAR;points.len()];
        if let Some(p)=child(1) {
            if op==MergeOperation::Over && mix==1.0 && !self.executor.prepared.graph.nodes().iter().any(|n|matches!(n.op,NodeOp::Push{..}|NodeOp::Pull{..}|NodeOp::Merge{operation:MergeOperation::Transient,..}|NodeOp::Container{..})) {
                let ids:Vec<_>=a.iter().enumerate().filter_map(|(i,p)|(p.rgba[3]<1.0).then_some(i)).collect();let coords:Vec<_>=ids.iter().map(|&i|points[i]).collect();
                if !coords.is_empty(){for (i,c) in ids.into_iter().zip(self.sample(p,&coords)?) {b[i]=c;}}
            } else {b=self.sample(p,points)?;}
        }
        Ok(a.into_iter().zip(b).map(|(a,b)|merge_pixel(a,b,op,mix)).collect())
    }
}

impl PacketExecutor {
    // A legacy data router may return an untouched raster with pending matrix metadata.
    // Only image consumers bake it; ordinary packet requests keep the original buffer.
    pub(super) fn materialize_pending(&self,node:NodeId,output:usize,request:RenderRequest,generation:u64)->Result<Arc<Packet>,String> {
        let raw=self.evaluate(node,output,request,generation)?;
        let name=if raw.channel(RASTER_CHANNEL).is_some(){RASTER_CHANNEL}else{"RGBA"};
        let Some(matrix)=raw.channel_transform(name) else {return Ok(raw);};
        if matrix==composition_node_api::IDENTITY_MATRIX || raw.raster(name).is_err() {return Ok(raw);}
        let size=self.native_raster_size(node,output).unwrap_or([request.canvas.0,request.canvas.1]);
        let full=Region{x:0,y:0,width:size[0],height:size[1]};
        let source=if request.region==full {raw}else{self.evaluate(node,output,RenderRequest{region:full,canvas:(size[0],size[1]),..request},generation)?};
        let raster=source.raster(name)?;
        let inverse=matrix_inverse(matrix);
        let crop=source.raster_info().and_then(|i|i.crop_bounds);
        let mut pixels=Vec::with_capacity(request.region.width as usize*request.region.height as usize);
        for y in request.region.y..request.region.y+request.region.height {for x in request.region.x..request.region.x+request.region.width {
            let pixel=inverse.and_then(|m|matrix_point(m,[x as f32+0.5,y as f32+0.5])).map_or(CLEAR,|p|raster_sample(raster,p,crop,InterpolationMode::Bilinear));pixels.push(pixel);
        }}
        let mut packet=(*source).clone();packet.upsert(name,Channel::Raster(Raster::new(request.region,pixels)?))?;
        let mut info=source.raster_info().cloned().unwrap_or(RasterInfo::new(RasterFormat::rgba32f(Some(size)),size)?);info.crop_bounds=None;packet.set_raster_info(info)?;
        Ok(Arc::new(packet))
    }
    // Fast path for a directly transformed authored curve on a constant source.
    // Keep the conservative coordinate sampler for textures, nonconstant inputs,
    // projective matrices, and intervening color/other operations.
    fn direct_curve_tile(&self,plan:&Plan,request:RenderRequest,scale:[f32;2],generation:u64)->Result<Option<Vec<Pixel>>,String> {
        let Kind::Spatial(Some(inverse),input)=plan.kind.as_ref() else {return Ok(None);};
        let Kind::Leaf(node,0)=input.kind.as_ref() else {return Ok(None);};
        let graph=&self.prepared.graph;
        let Some(instance)=graph.node(*node).filter(|n|!n.disabled && matches!(&n.op,NodeOp::PolyCurve{..})) else {return Ok(None);};
        let context=self.context_node_at(request.frame)?;
        let op=graph.resolved_operation(*node,request.frame,&context)?;
        let NodeOp::PolyCurve{curve_source,options,..}=&op else {return Ok(None);};
        if *curve_source==composition_core::CurveSource::Input || instance.inputs.get(1).copied().flatten().is_some() || (options.apply && options.operation!=MergeOperation::Over) {return Ok(None);}
        let Some(source)=instance.inputs.first().copied().flatten() else {return Ok(None);};
        let Some(source_node)=graph.node(source).filter(|n|!n.disabled && n.inputs.iter().all(Option::is_none)) else {return Ok(None);};
        if instance.input_outputs.first().copied().unwrap_or(0)!=0 {return Ok(None);}
        let background=match graph.resolved_operation(source_node.id,request.frame,&context)? {
            NodeOp::Background{rgba,width,height} if [width,height]==input.size=>Pixel::from_straight(rgba),
            NodeOp::Solid{rgba} if input.size==[self.prepared.render.width,self.prepared.render.height]=>Pixel::from_straight(rgba),
            _=>return Ok(None),
        };
        let Some(forward)=matrix_inverse(*inverse) else {return Ok(None);};
        if forward[2]!=[0.0,0.0,1.0] {return Ok(None);}
        let output_matrix=matrix_multiply([[1.0/scale[0],0.0,0.0],[0.0,1.0/scale[1],0.0],[0.0,0.0,1.0]],forward);
        let _timer=self.diagnostics_enabled.then(||NodeTimer{executor:self,node:*node,frame:request.frame,start:Instant::now()});
        let mut pixels=composition_node_basic::render_polycurve_affine(&op,request.region,output_matrix)?;
        let bounds=[0.0,0.0,input.size[0] as f32,input.size[1] as f32];
        for (i,pixel) in pixels.iter_mut().enumerate() {
            let x=request.region.x+(i%request.region.width as usize) as u32;
            let y=request.region.y+(i/request.region.width as usize) as u32;
            let point=[(x as f32+0.5)*scale[0],(y as f32+0.5)*scale[1]];
            if !matrix_point(*inverse,point).is_some_and(|p|inside(p,bounds)) {*pixel=CLEAR;}
            else if options.apply {*pixel=merge_pixel(*pixel,background,MergeOperation::Over,1.0);}
        }
        if self.generation.load(Ordering::Acquire)!=generation {return Err("render invalidated while rasterizing curves".into());}
        Ok(Some(pixels))
    }
    pub(super) fn deferred_packet(&self,node:NodeId,output:usize,request:RenderRequest,generation:u64,writer:Option<InterpolationMode>)->Result<Option<Arc<Packet>>,String> {
        if !self.registry.supports_builtin_parallelism() {return Ok(None);}
        if !self.prepared.graph.nodes().iter().any(|n|matches!(n.op,NodeOp::Pan{..}|NodeOp::Transform{..}|NodeOp::FourPoints{..}|NodeOp::Flip{..}|NodeOp::Blur{..}|NodeOp::Container{..})) {return Ok(None);}
        let builder=Builder{executor:self,context:self.context_node_at(request.frame)?,frame:request.frame,generation,project:[self.prepared.render.width,self.prepared.render.height],memo:RefCell::new(HashMap::new())};
        let Some(plan)=builder.build(&self.prepared.graph,node,output,None,&[],0)? else {return Ok(None);};
        if !plan.active {return Ok(None);}
        let sampler=Sampler{executor:self,frame:request.frame,generation,interpolation:writer.unwrap_or(InterpolationMode::Bilinear)};
        let scale=if writer.is_some(){[plan.size[0] as f32/request.canvas.0 as f32,plan.size[1] as f32/request.canvas.1 as f32]}else{[1.0,1.0]};
        let pixels=if let Some(pixels)=self.direct_curve_tile(&plan,request,scale,generation)? {pixels} else {
            let mut pixels=Vec::with_capacity(request.region.width as usize*request.region.height as usize);
            let mut points=Vec::with_capacity(BATCH);
            for y in request.region.y..request.region.y+request.region.height {for x in request.region.x..request.region.x+request.region.width {
                points.push([(x as f32+0.5)*scale[0],(y as f32+0.5)*scale[1]]);
                if points.len()==BATCH {pixels.extend(sampler.sample(&plan,&points)?);points.clear();}
            }}
            if !points.is_empty(){pixels.extend(sampler.sample(&plan,&points)?);}
            pixels
        };
        let mut packet=Packet::new();packet.insert(RASTER_CHANNEL,Channel::Raster(Raster::new(request.region,pixels)?))?;
        let size=if writer.is_some(){[request.canvas.0,request.canvas.1]}else{plan.size};
        let format=self.output_descriptions(node)?.get(output).and_then(|d|d.channels.iter().find_map(|c|match &c.contract{ChannelContract::Raster(f) if c.name==RASTER_CHANNEL=>Some(f.clone()),_=>None})).unwrap_or_else(||RasterFormat::rgba32f(Some(size)));
        let mut info=RasterInfo::new(format,size)?;
        info.crop_bounds=plan.output_crop().and_then(|b|resize_crop(b,plan.size,size));
        packet.set_raster_info(info)?;
        if self.generation.load(Ordering::Acquire)!=generation{return Err("render invalidated while materializing".into());}
        Ok(Some(Arc::new(packet)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Stripes;
    impl ExternalSource for Stripes {
        fn describe_raster(&self,_:NodeId)->Result<Option<RasterFormat>,String>{Ok(Some(RasterFormat::rgba32f(Some([8,4]))))}
        fn read(&self,_:NodeId,request:RenderRequest)->Result<Option<Packet>,String>{
            let mut pixels=Vec::new();for _ in 0..request.region.height{for x in request.region.x..request.region.x+request.region.width{pixels.push(Pixel::from_straight([(x%2) as f32,0.0,0.0,1.0]));}}
            let mut packet=Packet::new();packet.insert(RASTER_CHANNEL,Channel::Raster(Raster::new(request.region,pixels)?))?;Ok(Some(packet))
        }
    }
    fn executor(graph:Graph,output:NodeId)->PacketExecutor{
        PacketExecutor::new(Arc::new(PreparedGraph::new(graph,RenderSettings::for_output(output,8,4)).unwrap()),Arc::new(Stripes)).unwrap()
    }
    fn pan(x:f32)->NodeOp {let mut op=NodeOp::pan_default();if let NodeOp::Pan{move_by,..}=&mut op {move_by[0]=x;}op}
    #[test]
    fn affine_polycurve_renders_geometry_directly_without_background_raster() {
        let mut graph=Graph::default();
        let bg=graph.add(NodeOp::Background{rgba:[0.0;4],width:64,height:32},"BG").unwrap();
        let mut op=NodeOp::poly_curve_default();
        if let NodeOp::PolyCurve{curve,options,fill,fill_enabled,stroke_enabled,..}=&mut op {
            *curve=composition_core::PolyData::polygon([[4.0,4.0],[12.0,4.0],[12.0,12.0],[4.0,12.0]],true);
            *fill=[1.0,0.0,0.0,1.0];*fill_enabled=true;*stroke_enabled=false;options.width=64;options.height=32;options.apply=true;
        }
        let curve=graph.add(op,"Curve").unwrap();let t=graph.add(pan(20.0),"Pan").unwrap();
        graph.connect(bg,curve,0).unwrap();graph.connect(curve,t,0).unwrap();
        let e=PacketExecutor::new(Arc::new(PreparedGraph::new(graph,RenderSettings::for_output(t,64,32)).unwrap()),Arc::new(Stripes)).unwrap().with_node_diagnostics(true);
        let pixels=e.rgba_region_frame(t,0,1,Region{x:0,y:0,width:64,height:32}).unwrap();
        assert_eq!(pixels[8*64+8].rgba,[0.0;4]);assert!(pixels[8*64+28].rgba[0]>0.9);
        assert_eq!(e.node_diagnostics().get(&(1,curve)).unwrap().executions,1);
        assert!(e.node_diagnostics().get(&(1,bg)).is_none());
    }
    #[test]
    fn polycurve_source_tiles_are_reused_and_match_full_raster_across_boundary() {
        let mut graph=Graph::default();
        let bg=graph.add(NodeOp::Background{rgba:[0.0;4],width:520,height:16},"BG").unwrap();
        let mut op=NodeOp::poly_curve_default();
        if let NodeOp::PolyCurve{curve,options,fill,fill_enabled,stroke_enabled,..}=&mut op {
            *curve=composition_core::PolyData::polygon([[498.0,2.0],[518.0,2.0],[518.0,14.0],[498.0,14.0]],true);
            *fill=[1.0,0.0,0.0,1.0];*fill_enabled=true;*stroke_enabled=false;
            options.apply=false;options.width=520;options.height=16;
        }
        let curve=graph.add(op,"Curve").unwrap();let t=graph.add(pan(0.5),"Pan").unwrap();
        let color=graph.add(NodeOp::Exposure{stops:0.0},"Exposure").unwrap();
        graph.connect(bg,curve,0).unwrap();graph.connect(curve,color,0).unwrap();graph.connect(color,t,0).unwrap();
        let e=PacketExecutor::new(Arc::new(PreparedGraph::new(graph,RenderSettings::for_output(t,520,16)).unwrap()),Arc::new(Stripes)).unwrap().with_node_diagnostics(true);
        let first=Region{x:504,y:4,width:12,height:3};let second=Region{x:506,y:7,width:12,height:3};
        let a=e.rgba_region_frame(t,0,1,first).unwrap();let b=e.rgba_region_frame(t,0,1,second).unwrap();
        assert_eq!(e.node_diagnostics().get(&(1,curve)).unwrap().executions,2);
        assert!(e.node_diagnostics().get(&(1,curve)).unwrap().cache_hits>=2);
        let raw=e.request_native_frame(curve,0,1,Region{x:0,y:0,width:520,height:16}).unwrap();
        let raster=raw.raster(RASTER_CHANNEL).unwrap();let crop=raw.raster_info().and_then(|i|i.crop_bounds);
        for (region,pixels) in [(first,a),(second,b)] {
            for y in 0..region.height {for x in 0..region.width {
                let expected=raster_sample(raster,[(region.x+x) as f32,(region.y+y) as f32+0.5],crop,InterpolationMode::Bilinear);
                for (v,w) in pixels[(y*region.width+x) as usize].rgba.into_iter().zip(expected.rgba) {assert!((v-w).abs()<0.02);}
            }}
        }
    }
    #[test] fn opposing_subpixel_transforms_do_not_resample_across_exposure(){
        let mut graph=Graph::default();let source=graph.add(NodeOp::ImageInput,"Source").unwrap();let a=graph.add(pan(0.5),"A").unwrap();let grade=graph.add(NodeOp::Exposure{stops:1.0},"Exposure").unwrap();let b=graph.add(pan(-0.5),"B").unwrap();
        graph.connect(source,a,0).unwrap();graph.connect(a,grade,0).unwrap();graph.connect(grade,b,0).unwrap();let e=executor(graph,b);
        let pixels=e.rgba_region_frame(b,0,1,Region{x:0,y:0,width:8,height:4}).unwrap();for (i,p) in pixels.iter().enumerate(){assert!((p.rgba[0]-2.0*(i%2) as f32).abs()<1e-5);}
    }
    #[test] fn four_points_raw_packet_has_matrix_but_output_is_sampled(){
        let mut graph=Graph::default();let source=graph.add(NodeOp::ImageInput,"Source").unwrap();let mut op=NodeOp::four_points_default();if let NodeOp::FourPoints{corners,..}=&mut op{for p in corners{p[0]+=0.125;}}
        let t=graph.add(op,"Perspective").unwrap();graph.connect(source,t,0).unwrap();let e=executor(graph,t);let roi=Region{x:0,y:0,width:8,height:4};let raw=e.request_native_frame(t,0,1,roi).unwrap();assert!((raw.channel_transform(RASTER_CHANNEL).unwrap()[0][2]-1.0).abs()<1e-5);assert_eq!(raw.raster(RASTER_CHANNEL).unwrap().pixels[1].rgba[0],1.0);
        let pixels=e.rgba_region_frame(t,0,1,roi).unwrap();assert_eq!(pixels[0].rgba,[0.0;4]);assert!((pixels[2].rgba[0]-1.0).abs()<1e-5);
    }
    #[test] fn deferred_crop_metadata_is_global_and_writer_resizes_it(){
        let mut graph=Graph::default();
        let source=graph.add(NodeOp::ImageInput,"Source").unwrap();
        let pan_node=graph.add(pan(1.0),"Pan").unwrap();
        let crop=graph.add(NodeOp::Crop{x:2,y:1,width:4,height:2},"Crop").unwrap();
        let exposure=graph.add(NodeOp::Exposure{stops:1.0},"Exposure").unwrap();
        graph.connect(source,pan_node,0).unwrap();graph.connect(pan_node,crop,0).unwrap();graph.connect(crop,exposure,0).unwrap();
        let e=executor(graph,exposure);let generation=e.generation.load(Ordering::Acquire);
        let full=RenderRequest{region:Region{x:0,y:0,width:8,height:4},frame:1,canvas:(8,4)};
        let packet=e.deferred_packet(exposure,0,full,generation,None).unwrap().unwrap();
        assert_eq!(packet.raster_info().unwrap().crop_bounds,Some([2,1,6,3]));
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba,[0.0;4]);
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels[10].rgba,[2.0,0.0,0.0,1.0]);
        let tile=e.deferred_packet(exposure,0,RenderRequest{region:Region{x:2,y:1,width:1,height:1},..full},generation,None).unwrap().unwrap();
        assert_eq!(tile.raster_info().unwrap().crop_bounds,Some([2,1,6,3]));
        assert_eq!(tile.raster(RASTER_CHANNEL).unwrap().pixels[0].rgba,packet.raster(RASTER_CHANNEL).unwrap().pixels[10].rgba);
        let output=RenderRequest{region:Region{x:0,y:0,width:4,height:2},canvas:(4,2),..full};
        let scaled=e.deferred_packet(exposure,0,output,generation,Some(InterpolationMode::Bilinear)).unwrap().unwrap();
        assert_eq!(scaled.raster_info().unwrap().crop_bounds,Some([1,0,3,2]));
    }
    #[test] fn blur_roi_matches_full_result_and_zero_is_identity(){
        for radius in [0.0,3.0]{let mut graph=Graph::default();let source=graph.add(NodeOp::ImageInput,"Source").unwrap();let blur=graph.add(NodeOp::Blur{radius},"Blur").unwrap();graph.connect(source,blur,0).unwrap();let e=executor(graph,blur);
            let full=e.rgba_region_frame(blur,0,1,Region{x:0,y:0,width:8,height:4}).unwrap();let roi=e.rgba_region_frame(blur,0,1,Region{x:2,y:1,width:4,height:2}).unwrap();for y in 0..2 {for x in 0..4 {for k in 0..4 {assert!((roi[y*4+x].rgba[k]-full[(y+1)*8+x+2].rgba[k]).abs()<1e-5);}}}
            if radius==0.0{assert_eq!(full[1].rgba[0],1.0);}else{assert!(full[2].rgba[0]>0.0 && full[3].rgba[0]<1.0);}
        }
    }
}
