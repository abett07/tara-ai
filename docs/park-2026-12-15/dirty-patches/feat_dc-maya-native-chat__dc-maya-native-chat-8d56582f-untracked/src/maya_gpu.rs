//! Same-device Maya renderer. The mesh pass writes a texture; the UI pass samples it directly.
use rune::wgpu as w;
use std::collections::HashMap;
pub const SLOT: u32 = 0x4d415941;
pub fn bytes_f(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
pub struct MayaGpu {
    vb: w::Buffer,
    ib: w::Buffer,
    uniform: w::Buffer,
    count: u32,
    pipeline: w::RenderPipeline,
    group: w::BindGroup,
    view: w::TextureView,
    dview: w::TextureView,
    paint_module: w::ShaderModule,
    paint_layout: w::BindGroupLayout,
    paint_group: w::BindGroup,
    paint: HashMap<w::TextureFormat, w::RenderPipeline>,
}
impl MayaGpu {
    pub fn new(device: &w::Device, queue: &w::Queue, studio: bool, size: u32) -> Self {
        let (verts, indices) = crate::avatar3d::maya_gpu_mesh(studio);
        println!(
            "vertices={} triangles={}",
            verts.len() / 19,
            indices.len() / 3
        );
        let upload = |data: &[u8], usage| {
            let b = device.create_buffer(&w::BufferDescriptor {
                label: None,
                size: data.len() as u64,
                usage: usage | w::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&b, 0, data);
            b
        };
        let vb = upload(&bytes_f(&verts), w::BufferUsages::VERTEX);
        let ib = upload(
            &indices
                .iter()
                .flat_map(|i| i.to_le_bytes())
                .collect::<Vec<_>>(),
            w::BufferUsages::INDEX,
        );
        let uniform = upload(&[0u8; 32], w::BufferUsages::UNIFORM);
        let module = device.create_shader_module(w::ShaderModuleDescriptor {
            label: Some("Maya"),
            source: w::ShaderSource::Wgsl(
                include_str!("../assets/avatar-human/native/maya.wgsl").into(),
            ),
        });
        let attrs = w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Float32,4=>Float32x3,5=>Float32x3,6=>Float32x3];
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("Maya"),
            layout: None,
            vertex: w::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(w::VertexBufferLayout {
                    array_stride: 76,
                    step_mode: w::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            fragment: Some(w::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(w::ColorTargetState {
                    format: w::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: w::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: Some(w::DepthStencilState {
                format: w::TextureFormat::Depth24Plus,
                depth_write_enabled: Some(true),
                depth_compare: Some(w::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let group = device.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[w::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let extent = w::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        };
        let tex = |format, usage| {
            device.create_texture(&w::TextureDescriptor {
                label: None,
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let target = tex(
            w::TextureFormat::Rgba8Unorm,
            w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
        );
        let depth = tex(
            w::TextureFormat::Depth24Plus,
            w::TextureUsages::RENDER_ATTACHMENT,
        );
        let view = target.create_view(&Default::default());
        let dview = depth.create_view(&Default::default());

        let paint_module = device.create_shader_module(w::ShaderModuleDescriptor {
            label: Some("Maya GPU compose"),
            source: w::ShaderSource::Wgsl(
                include_str!("../assets/avatar-human/native/paint.wgsl").into(),
            ),
        });
        let paint_layout = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                w::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Float { filterable: true },
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Sampler(w::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&w::SamplerDescriptor {
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        let paint_group = device.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &paint_layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(&view),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            vb,
            ib,
            uniform,
            count: indices.len() as u32,
            pipeline,
            group,
            view,
            dview,
            paint_module,
            paint_layout,
            paint_group,
            paint: HashMap::new(),
        }
    }
    pub fn render(&self, queue: &w::Queue, encoder: &mut w::CommandEncoder, params: [f32; 8]) {
        queue.write_buffer(&self.uniform, 0, &bytes_f(&params));
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &self.view,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color {
                            r: 0.,
                            g: 0.,
                            b: 0.,
                            a: 0.,
                        }),
                        store: w::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &self.dview,
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: w::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.set_vertex_buffer(0, self.vb.slice(..));
            pass.set_index_buffer(self.ib.slice(..), w::IndexFormat::Uint32);
            pass.draw_indexed(0..self.count, 0, 0..1);
        }
    }
    pub fn paint(
        &mut self,
        device: &w::Device,
        pass: &mut w::RenderPass<'_>,
        format: w::TextureFormat,
        placement: [f32; 8],
    ) {
        let module = &self.paint_module;
        let layout = &self.paint_layout;
        let pipeline = self.paint.entry(format).or_insert_with(|| {
            let pl = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(layout)],
                immediate_size: 32,
            });
            device.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: Some("Maya direct texture composite"),
                layout: Some(&pl),
                vertex: w::VertexState {
                    module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(w::FragmentState {
                    module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(w::ColorTargetState {
                        format,
                        blend: Some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: w::ColorWrites::ALL,
                    })],
                }),
                primitive: w::PrimitiveState {
                    topology: w::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.paint_group, &[]);
        pass.set_immediates(0, &bytes_f(&placement));
        pass.draw(0..4, 0..1);
    }
}
/// Pure non-speech motion; no voice provider or lip sync.
pub fn idle_params(time: f32, thinking: bool) -> [f32; 8] {
    let t = time.max(0.);
    let phase = t.rem_euclid(4.3);
    let blink = (1. - ((phase - 3.8) / 0.11).abs()).clamp(0., 1.);
    [
        if thinking {
            0.095 + 0.045 * (t * 0.8).sin()
        } else {
            0.055 * (t * 0.85).sin()
        },
        0.012 * (t * 1.4).sin(),
        0.,
        0.,
        blink,
        0.,
        if thinking { 0.04 } else { 0.13 },
        0.,
    ]
}
