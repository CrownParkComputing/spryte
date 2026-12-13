// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Host presentation policy (CLEAN-ROOM.md §6; brief 089): cel spans collected
//! by the core, shaded once per span on the host and drawn as flat quads over
//! the upscaled frame. Nothing here feeds back into execution.
//!
//! Spans whose PPMP programming reads the framebuffer (feedback) are not
//! claimed: `ppmp::process` refuses them without source-B data, and the
//! native software path has already painted those pixels into the base frame,
//! so skipping them costs nothing but crispness on those runs.

use eframe::egui_wgpu::wgpu;
use retro3do_core::madam::ccb::Flags;
use retro3do_core::madam::pixel::{self, Sample};
use retro3do_core::madam::ppmp::{self, Value};
use retro3do_core::madam::trace::Trace;

/// One shaded vertex: pixel coordinates in the output frame, flat RGBA.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vert {
    pub pos: [f32; 2],
    pub rgba: [f32; 4],
}

const SHADER_SRC: &str = r"
struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) rgba: vec4f,
};

struct Params {
    size: vec2f,
    pad: vec2f,
};
@group(0) @binding(0) var<uniform> params: Params;

@vertex
fn vs(@location(0) pos: vec2f, @location(1) rgba: vec4f) -> VsOut {
    var out: VsOut;
    // positions are native frame pixels; the target is the frame scaled
    let clip = pos / params.size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    out.pos = vec4f(clip, 0.0, 1.0);
    out.rgba = rgba;
    return out;
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4f {
    return in.rgba;
}
";

pub struct SpanRenderer {
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    bind: wgpu::BindGroup,
    verts: wgpu::Buffer,
    capacity: usize,
}

impl SpanRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cel-spans"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SRC.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cel-spans"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cel-span-params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cel-spans"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cel-spans"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cel-spans"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vert>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let capacity = 1 << 20; // vertices, not bytes: 24 MB worst-case buffer
        let verts = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cel-span-verts"),
            size: (capacity * std::mem::size_of::<Vert>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            params,
            bind,
            verts,
            capacity,
        }
    }

    /// Draw `verts` (already scaled into output pixel space) over the frame
    /// that the scaler just produced. `encoder` continues the scaler's pass:
    /// the caller owns pass creation so ordering stays base-then-spans.
    /// `native_w`/`native_h` are the frame pixel dimensions the vertex
    /// positions are expressed in (they map onto the whole target).
    pub fn draw(
        &self,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
        native_w: u32,
        native_h: u32,
        vert_count: usize,
    ) {
        if vert_count == 0 {
            return;
        }
        let uniform = [native_w as f32, native_h as f32, 0.0, 0.0];
        queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&uniform));
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.verts.slice(..));
        pass.draw(0..vert_count as u32, 0..1);
    }

    pub fn vertex_buffer(&self) -> &wgpu::Buffer {
        &self.verts
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }
}

/// Evaluate one trace into flat-shaded quads in output pixel space.
/// `scale_x`/`scale_y` map native frame pixels onto the output target.
/// Returns the vertex list; spans the host cannot claim are dropped.
pub fn shade_spans(trace: &Trace, scale_x: f32, scale_y: f32, out: &mut Vec<Vert>) {
    out.clear();
    for span in &trace.spans {
        let Some(cel) = trace.cels.get(span.cel as usize) else {
            continue;
        };
        let sample = Sample {
            pin: span.pin,
            transparent: false,
        };
        let flags = Flags(span.flags);
        let Ok(pixel) = pixel::decode(
            sample,
            cel.preamble,
            flags,
            &trace.palette,
            pixel::padding(flags, cel.preamble.bits_per_pixel),
        ) else {
            continue;
        };
        // No `secondary` is supplied: feedback reads fail here, and those
        // spans fall back to the already-painted native frame underneath.
        let Ok(output) = ppmp::process(&pixel, flags, span.pixel_control) else {
            continue;
        };
        if output.transparent {
            continue;
        }
        let word = match output.value {
            Value::Rgb555(word) => word,
            Value::Linear8(_) => continue, // not resolved into components yet
        };
        let r = ((word >> 10) & 0x1f) as f32 / 31.0;
        let g = ((word >> 5) & 0x1f) as f32 / 31.0;
        let b = (word & 0x1f) as f32 / 31.0;
        let rgba = [r, g, b, 1.0];
        let x0 = span.x0 as f32 * scale_x;
        let x1 = span.x1 as f32 * scale_x;
        let y0 = span.y as f32 * scale_y;
        let y1 = (span.y + 1) as f32 * scale_y;
        // Two triangles, painter's order preserved by buffer order.
        out.push(Vert {
            pos: [x0, y0],
            rgba,
        });
        out.push(Vert {
            pos: [x1, y0],
            rgba,
        });
        out.push(Vert {
            pos: [x0, y1],
            rgba,
        });
        out.push(Vert {
            pos: [x0, y1],
            rgba,
        });
        out.push(Vert {
            pos: [x1, y0],
            rgba,
        });
        out.push(Vert {
            pos: [x1, y1],
            rgba,
        });
    }
}
