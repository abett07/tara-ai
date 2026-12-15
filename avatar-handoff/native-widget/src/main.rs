// T.A.R.A. native circular companion widget spike (Rust + wgpu, NOT WASM).
// Contract: 48B interleaved vertex (pos/normal/uv/tangent f32x4), u32 indices,
// sparse morphIndex u32 + morphDelta f32x3 flat arrays, 52-entry range table.
// ICT-FaceKit buffers (MIT, see assets/THIRD_PARTY_LICENSES.md). No math face.
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

const HEAD: u32 = 256; // offscreen backing buffer per widget
const COMP_W: u32 = 960;
const COMP_H: u32 = 640;
const FRAMES: u32 = 240;

struct Mesh {
    base: Vec<f32>, // flat, 12 f32/vertex (48B)
    indices: Vec<u32>,
    morph_index: Vec<u32>,
    morph_delta: Vec<f32>, // flat, 3 f32/entry
    ranges: Vec<(u32, u32)>,
}
impl Mesh {
    fn load(dir: &str, lod: &str) -> Self {
        let rd = |n: &str| std::fs::read(format!("{dir}/{lod}.{n}")).expect(n);
        let f32s = |b: Vec<u8>| b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>();
        let u32s = |b: Vec<u8>| b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>();
        let txt = std::fs::read_to_string(format!("{dir}/{lod}.morphRanges.json")).unwrap();
        let nums: Vec<u32> = txt.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty())
            .map(|s| s.parse().unwrap()).collect();
        let ranges = nums.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        Mesh { base: f32s(rd("vertices.bin")), indices: u32s(rd("indices.bin")),
               morph_index: u32s(rd("morphIndex.bin")), morph_delta: f32s(rd("morphDelta.bin")), ranges }
    }
    fn deform(&self, weights: &[f32; 52], out: &mut Vec<f32>) {
        out.clone_from(&self.base);
        for (m, &w) in weights.iter().enumerate() {
            if w.abs() <= 0.005 { continue; }
            let (off, cnt) = self.ranges[m];
            for e in off..off + cnt {
                let v = self.morph_index[e as usize] as usize * 12;
                for a in 0..3 { out[v + a] += self.morph_delta[e as usize * 3 + a] * w; }
            }
        }
    }
    fn tris(&self) -> usize { self.indices.len() / 3 }
}

const HEAD_WGSL: &str = r#"
struct U { rot: vec4<f32>, misc: vec4<f32> }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var lut: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
struct VSOut { @builtin(position) pos: vec4<f32>, @location(0) n: vec3<f32>, @location(1) wp: vec3<f32> }
@vertex fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>) -> VSOut {
  let cy = cos(u.rot.x); let sy = sin(u.rot.x); let cx = cos(u.rot.y); let sx = sin(u.rot.y);
  var q = p - vec3<f32>(0.0, -0.01, 0.0);
  q = vec3<f32>(cy*q.x + sy*q.z, q.y, -sy*q.x + cy*q.z);
  q = vec3<f32>(q.x, cx*q.y - sx*q.z, sx*q.y + cx*q.z);
  var nn = vec3<f32>(cy*n.x + sy*n.z, n.y, -sy*n.x + cy*n.z);
  nn = vec3<f32>(nn.x, cx*nn.y - sx*nn.z, sx*nn.y + cx*nn.z);
  var o: VSOut;
  o.pos = vec4<f32>(q.x / 0.150, q.y / 0.150, 0.5 - q.z * 2.0, 1.0);
  o.n = nn; o.wp = q;
  return o;
}
@fragment fn fs(in: VSOut) -> @location(0) vec4<f32> {
  let N = normalize(in.n);
  let L = normalize(vec3<f32>(0.45, 0.65, 0.8));
  let ndl = dot(N, L);
  // Pre-integrated skin LUT: 1 fetch, x=NdotL[-1,1], y=curvature (Agent 3 asset)
  let lutv = textureSample(lut, samp, vec2<f32>(ndl * 0.5 + 0.5, 0.18)).rgb;
  let skin = vec3<f32>(0.80, 0.58, 0.46);
  var col = skin * (0.22 + 1.15 * lutv);
  // SH-ish ambient + strong silhouette rim (small-widget readability)
  col += skin * 0.10 * (0.5 + 0.5 * N.y);
  let rim = pow(1.0 - max(N.z, 0.0), 2.6);
  col += vec3<f32>(0.55, 0.25, 1.0) * rim * 0.85;
  col += vec3<f32>(0.2, 0.85, 1.0) * pow(max(dot(reflect(-L, N), vec3<f32>(0.0,0.0,1.0)), 0.0), 42.0) * 0.35;
  return vec4<f32>(pow(col, vec3<f32>(0.85)), 1.0);
}
"#;

const COMP_WGSL: &str = r#"
struct U { pad: vec4<f32>, misc: vec4<f32> } // misc.x=time misc.y=state(0 conn,1 talk,2 think)
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var head1: texture_2d<f32>;
@group(0) @binding(2) var head2: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  var p = array<vec2<f32>,3>(vec2<f32>(-1.0,-1.0), vec2<f32>(3.0,-1.0), vec2<f32>(-1.0,3.0));
  return vec4<f32>(p[i], 0.0, 1.0);
}
fn rect(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>) -> f32 {
  let d = abs(p - c) - h;
  return 1.0 - smoothstep(0.0, 2.0, max(d.x, d.y));
}
fn widget(p: vec2<f32>, c: vec2<f32>, r: f32, tex: u32) -> vec4<f32> {
  let d = length(p - c);
  if (d > r + 4.0) { return vec4<f32>(0.0); }
  let ring_col = select(select(vec3<f32>(0.2,0.95,0.55), vec3<f32>(0.65,0.3,1.0), u.misc.y > 0.5),
                        vec3<f32>(1.0,0.7,0.2), u.misc.y > 1.5);
  let pulse = 0.75 + 0.25 * sin(u.misc.x * 4.0);
  if (d > r) { return vec4<f32>(ring_col * pulse, 1.0 - smoothstep(r + 2.0, r + 4.0, d)); }
  let uv = (p - c) / (2.0 * r) + 0.5;
  var col: vec3<f32>;
  if (tex == 0u) { col = textureSample(head1, samp, uv).rgb; }
  else { col = textureSample(head2, samp, uv).rgb; }
  // subtle inner vignette + state glow at rim
  col += ring_col * pow(d / r, 6.0) * 0.35 * pulse;
  return vec4<f32>(col, 1.0);
}
@fragment fn fs(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {
  let p = fc.xy;
  var col = vec3<f32>(0.045, 0.05, 0.075); // chat bg
  // right companion rail + header bar + message bars (layout mock, native-drawn)
  col = mix(col, vec3<f32>(0.075,0.08,0.11), rect(p, vec2<f32>(835.0,320.0), vec2<f32>(125.0,320.0)));
  col = mix(col, vec3<f32>(0.07,0.075,0.105), rect(p, vec2<f32>(480.0,42.0), vec2<f32>(480.0,42.0)));
  for (var i = 0; i < 6; i++) {
    let y = 150.0 + f32(i) * 74.0;
    let w = 230.0 + 90.0 * sin(f32(i) * 2.3);
    col = mix(col, vec3<f32>(0.11,0.12,0.16), rect(p, vec2<f32>(60.0 + w, y), vec2<f32>(w, 24.0)));
  }
  // name + status bars under desktop widget, status dot
  col = mix(col, vec3<f32>(0.55,0.58,0.68), rect(p, vec2<f32>(835.0,238.0), vec2<f32>(52.0,6.0)));
  col = mix(col, vec3<f32>(0.32,0.35,0.45), rect(p, vec2<f32>(835.0,262.0), vec2<f32>(38.0,5.0)));
  let w1 = widget(p, vec2<f32>(835.0, 140.0), 70.0, 0u); // 140px desktop, LOD1
  col = mix(col, w1.rgb, w1.a);
  let w2 = widget(p, vec2<f32>(52.0, 42.0), 40.0, 1u);   // 80px mobile pill, LOD2
  // mobile pill only inside header strip visual: draw anyway at header left
  col = mix(col, w2.rgb, w2.a * step(p.y, 84.0));
  return vec4<f32>(col, 1.0);
}
"#;

struct App { done: bool }
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.done { return; }
        self.done = true;
        let win = Arc::new(el.create_window(Window::default_attributes()
            .with_title("T.A.R.A. native companion widget (wgpu)")
            .with_inner_size(winit::dpi::LogicalSize::new(COMP_W, COMP_H))).unwrap());
        run(win);
        el.exit();
    }
    fn window_event(&mut self, _el: &ActiveEventLoop, _id: WindowId, _e: WindowEvent) {}
}

fn tex(device: &wgpu::Device, w: u32, h: u32, usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor { label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm, usage, view_formats: &[] })
}

fn run(win: Arc<Window>) {
    let args: Vec<String> = std::env::args().collect();
    let assets = args.get(1).map(|s| s.as_str()).unwrap_or("assets");
    let out = args.get(2).map(|s| s.as_str()).unwrap_or(".");
    let lod1 = Mesh::load(assets, "lod1");
    let lod2 = Mesh::load(assets, "lod2");
    println!("buffers lod1 verts={} tris={} morphEntries={} ranges={} lod2 verts={} tris={} morphEntries={}",
        lod1.base.len()/12, lod1.tris(), lod1.morph_index.len(), lod1.ranges.len(),
        lod2.base.len()/12, lod2.tris(), lod2.morph_index.len());

    let instance = wgpu::Instance::default();
    let surface = instance.create_surface(win.clone()).unwrap();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface), force_fallback_adapter: false, apply_limit_buckets: false })).expect("adapter");
    let info = adapter.get_info();
    println!("adapter name={} vendor={} device={} backend={:?} type={:?}",
        info.name, info.vendor, info.device, info.backend, info.device_type);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");
    let caps = surface.get_capabilities(&adapter);
    let format = caps.formats[0];
    let size = win.inner_size();
    surface.configure(&device, &wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT, format,
        width: size.width.max(1), height: size.height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync, alpha_mode: caps.alpha_modes[0],
        view_formats: vec![], desired_maximum_frame_latency: 2, color_space: wgpu::SurfaceColorSpace::Auto });

    let mkbuf = |data: &[u8], usage: wgpu::BufferUsages| {
        let b = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: data.len() as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        queue.write_buffer(&b, 0, data); b };
    let bytes = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    let ibytes = |v: &[u32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    let vb1 = mkbuf(&bytes(&lod1.base), wgpu::BufferUsages::VERTEX);
    let ib1 = mkbuf(&ibytes(&lod1.indices), wgpu::BufferUsages::INDEX);
    let vb2 = mkbuf(&bytes(&lod2.base), wgpu::BufferUsages::VERTEX);
    let ib2 = mkbuf(&ibytes(&lod2.indices), wgpu::BufferUsages::INDEX);

    // skin LUT texture (Agent 3, 256x256 RGBA8)
    let lut_data = std::fs::read(format!("{assets}/skin-lut.bin")).unwrap();
    let lut = tex(&device, 256, 256, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
    queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &lut, mip_level: 0,
        origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        &lut_data, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256*4), rows_per_image: Some(256) },
        wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });

    let head_tex1 = tex(&device, HEAD, HEAD, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
    let head_tex2 = tex(&device, HEAD, HEAD, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
    let depth = device.create_texture(&wgpu::TextureDescriptor { label: None,
        size: wgpu::Extent3d { width: HEAD, height: HEAD, depth_or_array_layers: 1 },
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth24Plus, usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[] });
    let comp_tex = tex(&device, COMP_W, COMP_H, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);

    let uni = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 32,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let head_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None, source: wgpu::ShaderSource::Wgsl(HEAD_WGSL.into()) });
    let head_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[
        wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
        wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
        wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }] });
    let head_bg = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &head_bgl, entries: &[
        wgpu::BindGroupEntry { binding: 0, resource: uni.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&lut.create_view(&Default::default())) },
        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) }] });
    let head_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None, bind_group_layouts: &[Some(&head_bgl)], immediate_size: 0 })),
        vertex: wgpu::VertexState { module: &head_shader, entry_point: Some("vs"), compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                    wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x3 }] })] },
        fragment: Some(wgpu::FragmentState { module: &head_shader, entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
        primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth24Plus,
            depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(), bias: Default::default() }),
        multisample: Default::default(), multiview_mask: None, cache: None });

    let comp_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None, source: wgpu::ShaderSource::Wgsl(COMP_WGSL.into()) });
    let comp_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[
        wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
        wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
        wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
        wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }] });
    let comp_bg = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &comp_bgl, entries: &[
        wgpu::BindGroupEntry { binding: 0, resource: uni.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&head_tex1.create_view(&Default::default())) },
        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&head_tex2.create_view(&Default::default())) },
        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sampler) }] });
    let mk_comp = |fmt: wgpu::TextureFormat| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None, bind_group_layouts: &[Some(&comp_bgl)], immediate_size: 0 })),
        vertex: wgpu::VertexState { module: &comp_shader, entry_point: Some("vs"),
            compilation_options: Default::default(), buffers: &[] },
        fragment: Some(wgpu::FragmentState { module: &comp_shader, entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: fmt, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
        primitive: Default::default(), depth_stencil: None,
        multisample: Default::default(), multiview_mask: None, cache: None });
    let comp_pipe_tex = mk_comp(wgpu::TextureFormat::Rgba8Unorm);
    let comp_pipe_surf = mk_comp(format);

    let mut deformed1: Vec<f32> = Vec::new();
    let mut deformed2: Vec<f32> = Vec::new();
    let start = Instant::now();
    let mut frame_ms: Vec<f64> = Vec::new();
    for f in 0..FRAMES {
        let ft = Instant::now();
        let t = f as f32 / 60.0;
        // ARKit indices: eyeBlink L/R 8/9, jawOpen 24, mouthSmile L/R 43/44 (manifest order)
        let blink = if (t % 3.4) > 3.22 { ((t % 3.4) - 3.22) / 0.18 } else { 0.0 };
        let blink = (blink * std::f32::consts::PI).sin().clamp(0.0, 1.0);
        let mut w = [0f32; 52];
        w[8] = blink; w[9] = blink;
        w[24] = 0.38 + 0.30 * (t * 7.0).sin().abs(); // talking jaw
        w[43] = 0.72; w[44] = 0.72;                  // smile
        lod1.deform(&w, &mut deformed1);
        lod2.deform(&w, &mut deformed2);
        queue.write_buffer(&vb1, 0, &bytes(&deformed1));
        queue.write_buffer(&vb2, 0, &bytes(&deformed2));
        let state = ((t / 1.4) as u32 % 3) as f32;
        let uni_data: [f32; 8] = [0.16 * (t * 0.7).sin(), 0.05 * (t * 1.1).sin(), 0.0, 0.0, t, state, 0.0, 0.0];
        // head shader reads rot from first vec4, comp reads misc=time/state at offset 16 via same buffer layout trick:
        queue.write_buffer(&uni, 0, &bytes(&uni_data));

        let mut enc = device.create_command_encoder(&Default::default());
        for (target, vb, ib, nidx) in [(&head_tex1, &vb1, &ib1, lod1.indices.len()),
                                       (&head_tex2, &vb2, &ib2, lod2.indices.len())] {
            let view = target.create_view(&Default::default());
            let dview = depth.create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.05, g: 0.045, b: 0.09, a: 1.0 }),
                        store: wgpu::StoreOp::Store }, depth_slice: None })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &dview,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
            pass.set_pipeline(&head_pipe);
            pass.set_bind_group(0, &head_bg, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..nidx as u32, 0, 0..1);
        }
        // composite to offscreen (screenshot) + surface (native window)
        let cview = comp_tex.create_view(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &cview, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    depth_slice: None })],
                depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
            pass.set_pipeline(&comp_pipe_tex);
            pass.set_bind_group(0, &comp_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([enc.finish()]);
        if let wgpu::CurrentSurfaceTexture::Success(frame) = surface.get_current_texture() {
            let sview = frame.texture.create_view(&Default::default());
            let mut enc2 = device.create_command_encoder(&Default::default());
            {
                let mut pass = enc2.begin_render_pass(&wgpu::RenderPassDescriptor { label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &sview, resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                        depth_slice: None })],
                    depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
                pass.set_pipeline(&comp_pipe_surf);
                pass.set_bind_group(0, &comp_bg, &[]);
                pass.draw(0..3, 0..1);
            }
            queue.submit([enc2.finish()]);
            queue.present(frame);
        }
        device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).ok();
        frame_ms.push(ft.elapsed().as_secs_f64() * 1000.0);
    }
    let total = start.elapsed().as_secs_f64();
    frame_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let avg = frame_ms.iter().sum::<f64>() / frame_ms.len() as f64;
    println!("proof frames={} wall_s={:.2} fps_wall={:.1} frame_ms_avg={:.2} p95={:.2} drawCalls=4 tris={} backing=256x256 desktop=140px mobile=80px",
        FRAMES, total, FRAMES as f64 / total, avg, frame_ms[(FRAMES as f64 * 0.95) as usize],
        lod1.tris() + lod2.tris());

    // readback composite + head1 as PPM
    for (name, texture, w, h) in [("composite", &comp_tex, COMP_W, COMP_H), ("head256", &head_tex1, HEAD, HEAD)] {
        let bpr = (w * 4 + 255) / 256 * 256;
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout {
                offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).ok();
        let data = slice.get_mapped_range().unwrap();
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        for y in 0..h { for x in 0..w {
            let i = (y * bpr + x * 4) as usize;
            ppm.extend_from_slice(&[data[i], data[i+1], data[i+2]]);
        }}
        std::fs::write(format!("{out}/{name}.ppm"), ppm).unwrap();
        println!("wrote {out}/{name}.ppm");
    }
    // hold window visible for external screenshot
    std::thread::sleep(std::time::Duration::from_secs(4));
}

fn main() {
    let el = EventLoop::new().unwrap();
    let mut app = App { done: false };
    el.run_app(&mut app).unwrap();
}
