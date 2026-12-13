// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Authority: Brief 034, The console in the window / What the launcher does with it;
//! Panasonic FZ-1 service manual, sections 1-2 and 1-3, printed pp.1-1–1-2;
//! Panasonic FZ-1 Technical Guide (US), section 4-3-2, printed p.4-6 (PDF p.28).
//! Host scene only. No device commands, reconstruction or machine-time changes.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use gltf::animation::util::ReadOutputs;
use sdl3::video::Window;
use ultraviolet::{Mat4, Vec3, Vec4};
use wgpu::rwh::{DisplayHandle, HandleError, HasDisplayHandle, RawDisplayHandle};
use wgpu::util::DeviceExt;

use retro3do_core::enhance::present::PresentedFrame;

pub const MODEL: &[u8] = include_bytes!("../../../assets/console/fz1.glb");

/// Observations, never inferred from video, elapsed time or a selected profile.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub running: bool,
    pub reading: bool,
    /// Increment only after a successful medium replacement. First observation
    /// establishes the initial disc; subsequent changes open the tray.
    pub disc_revision: u64,
}

/// Cumulative successful host-medium reads. This excludes image decoding done
/// while mounting; it observes only bytes the mounted drive medium supplies.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MediumReads {
    pub calls: u64,
    pub bytes: u64,
}

/// Shared host-medium observation. Reads remain synchronous and byte-exact.
/// Authority: Brief 035, host.thread: observations move with the worker.
#[derive(Debug, Default, Clone)]
pub struct Activity {
    reading: Arc<AtomicBool>,
    revision: Arc<AtomicU64>,
    calls: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
}

impl Activity {
    pub fn begin_quantum(&self) {
        //! Authority: Brief 034, What the launcher does with it.
        // Corpus provides no LED timing at this API boundary. Display actual
        // nonempty medium reads for one host execution quantum; never pulse a
        // lamp merely because a disc is mounted. Timed LED captures would settle it.
        self.reading.store(false, Ordering::Relaxed);
    }

    pub fn snapshot(&self, running: bool) -> Snapshot {
        //! Authority: Brief 034, What the launcher does with it.
        Snapshot {
            running,
            reading: running && self.reading.load(Ordering::Relaxed),
            disc_revision: self.revision.load(Ordering::Relaxed),
        }
    }

    pub fn medium_reads(&self) -> MediumReads {
        //! Authority: Brief 044, machine.boot_title, Constraints and deliverables.
        // This is host observation, not a drive-register or timing model.
        MediumReads {
            calls: self.calls.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn mounted(&self) {
        //! Authority: Brief 034, What the launcher does with it.
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn watch<T>(&self, medium: T) -> Observed<T> {
        //! Authority: Brief 034, What the launcher does with it.
        Observed {
            medium,
            activity: self.clone(),
        }
    }
}

pub(crate) struct Observed<T> {
    medium: T,
    activity: Activity,
}

impl<T: Read> Read for Observed<T> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        //! Authority: Brief 034, What the launcher does with it.
        let count = self.medium.read(bytes)?;
        if count != 0 {
            self.activity.reading.store(true, Ordering::Relaxed);
            self.activity.calls.fetch_add(1, Ordering::Relaxed);
            self.activity
                .bytes
                .fetch_add(count as u64, Ordering::Relaxed);
        }
        Ok(count)
    }
}

impl<T: Seek> Seek for Observed<T> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        //! Authority: Brief 034, What the launcher does with it.
        self.medium.seek(position)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Power,
    OpenClose,
}

/// Visual state; caller owns the effect of power presses on execution.
#[derive(Debug, Default)]
pub struct Console {
    pub snapshot: Snapshot,
    revision: Option<u64>,
    pub tray_open: bool,
    tray_time: f32,
    pressed: Option<Button>,
}

impl Console {
    pub fn observe(&mut self, snapshot: Snapshot) {
        //! Authority: Brief 034, What the launcher does with it;
        //! FZ-1 service manual, section 1-3, READY / ACCESS indicators.
        if self
            .revision
            .is_some_and(|last| last != snapshot.disc_revision)
        {
            self.tray_open = true;
        }
        self.revision = Some(snapshot.disc_revision);
        self.snapshot = Snapshot {
            reading: snapshot.running && snapshot.reading,
            ..snapshot
        };
    }

    pub fn press(&mut self, button: Button) {
        //! Authority: Brief 034, What the launcher does with it;
        //! FZ-1 service manual, section 1-3, POWER / OPEN/CLOSE switches.
        self.pressed = Some(button);
        if button == Button::OpenClose {
            self.tray_open = !self.tray_open;
        }
    }

    pub fn release(&mut self) {
        //! Authority: Brief 034, What the launcher does with it.
        self.pressed = None;
    }

    fn tick(&mut self, elapsed: Duration, duration: f32) {
        //! Authority: Brief 034, What the launcher does with it; model README, TrayOpen.
        // Host animation time only. A changed disc holds the drawer open until
        // OPEN/CLOSE; neither corpus nor brief specifies an auto-close delay.
        let delta = elapsed.as_secs_f32();
        self.tray_time =
            (self.tray_time + if self.tray_open { delta } else { -delta }).clamp(0.0, duration);
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    colour: [f32; 4],
    part: u32,
}

struct Asset {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    tray: Vec<(f32, [f32; 3])>,
}

impl Asset {
    fn load(bytes: &[u8]) -> Result<Self, String> {
        //! Authority: Brief 034, The renderer; model README, The node tree / TrayOpen.
        let gltf = gltf::Gltf::from_slice(bytes).map_err(|error| error.to_string())?;
        let blob = gltf
            .blob
            .as_deref()
            .ok_or("console GLB has no binary buffer")?;
        if gltf
            .buffers()
            .any(|b| !matches!(b.source(), gltf::buffer::Source::Bin))
        {
            return Err("console GLB must be self-contained".into());
        }
        for name in [
            "Screen",
            "PowerButton",
            "OpenCloseButton",
            "ReadyLamp",
            "AccessLamp",
            "TrayRoot",
        ] {
            if gltf
                .nodes()
                .filter(|node| node.name() == Some(name))
                .count()
                != 1
            {
                return Err(format!("console GLB needs exactly one {name} node"));
            }
        }
        let mut asset = Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            tray: Vec::new(),
        };
        let scene = gltf
            .default_scene()
            .ok_or("console GLB has no default scene")?;
        for node in scene.nodes() {
            asset.node(node, Mat4::identity(), false, blob)?;
        }
        let animation = gltf
            .animations()
            .find(|a| a.name() == Some("TrayOpen"))
            .ok_or("console GLB has no TrayOpen clip")?;
        for channel in animation.channels() {
            if channel.target().node().name() != Some("TrayRoot") {
                continue;
            }
            if channel.sampler().interpolation() != gltf::animation::Interpolation::Linear {
                return Err("TrayOpen must contain baked linear samples".into());
            }
            let reader = channel.reader(|_| Some(blob));
            let times = reader.read_inputs().ok_or("TrayOpen lacks times")?;
            if let Some(ReadOutputs::Translations(values)) = reader.read_outputs() {
                asset.tray = times.zip(values).collect();
            }
        }
        if asset.tray.len() < 2
            || asset
                .tray
                .iter()
                .any(|(time, value)| !time.is_finite() || value.iter().any(|v| !v.is_finite()))
            || asset.tray.windows(2).any(|pair| pair[0].0 >= pair[1].0)
        {
            return Err("TrayOpen needs finite, increasing translation samples".into());
        }
        // Blender exports frame 1 at 1/60 s. Playback is relative to the first
        // sample; retain the clip's measured duration rather than guessing .6 s.
        let start = asset.tray[0].0;
        for (time, _) in &mut asset.tray {
            *time -= start;
        }
        Ok(asset)
    }

    fn node(
        &mut self,
        node: gltf::Node<'_>,
        parent: Mat4,
        moving: bool,
        blob: &[u8],
    ) -> Result<(), String> {
        //! Authority: Brief 034, The renderer; model README, The node tree a front end sees.
        let world = parent * Mat4::from(node.transform().matrix());
        let moving = moving || node.name() == Some("TrayRoot");
        let part = match node.name() {
            Some("Screen") => 1,
            Some("ReadyLamp") => 2,
            Some("AccessLamp") => 3,
            Some("PowerButton") => 5,
            Some("OpenCloseButton") => 6,
            _ => {
                if moving {
                    4
                } else {
                    0
                }
            }
        };
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                if primitive.mode() != gltf::mesh::Mode::Triangles {
                    return Err("console mesh must be triangulated".into());
                }
                let reader = primitive.reader(|_| Some(blob));
                let positions: Vec<_> = reader
                    .read_positions()
                    .ok_or("console positions missing")?
                    .collect();
                let normals: Vec<_> = reader
                    .read_normals()
                    .ok_or("console normals missing")?
                    .collect();
                let uv: Vec<_> = reader
                    .read_tex_coords(0)
                    .map(|v| v.into_f32().collect())
                    .unwrap_or_default();
                let colour = primitive
                    .material()
                    .pbr_metallic_roughness()
                    .base_color_factor();
                let base = self.vertices.len() as u32;
                let normal_matrix = world.inversed().transposed();
                for (i, position) in positions.iter().enumerate() {
                    self.vertices.push(Vertex {
                        position: world.transform_point3(Vec3::from(*position)).into(),
                        normal: normal_matrix
                            .transform_vec3(Vec3::from(normals[i]))
                            .normalized()
                            .into(),
                        uv: uv.get(i).copied().unwrap_or([0.0; 2]),
                        colour,
                        part,
                    });
                }
                let indices = reader.read_indices().ok_or("console indices missing")?;
                self.indices
                    .extend(indices.into_u32().map(|index| base + index));
            }
        }
        for child in node.children() {
            self.node(child, world, moving, blob)?;
        }
        Ok(())
    }

    fn translation(&self, time: f32) -> [f32; 3] {
        //! Authority: Brief 034, What the launcher does with it; model README, TrayOpen.
        let right = self
            .tray
            .partition_point(|(t, _)| *t < time)
            .min(self.tray.len() - 1);
        let (t1, b) = self.tray[right];
        let (t0, a) = self.tray[right.saturating_sub(1)];
        let mix = if t1 == t0 {
            0.0
        } else {
            (time - t0) / (t1 - t0)
        };
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * mix - self.tray[0].1[i])
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    camera: [f32; 16],
    tray: [f32; 4],
    lamps_buttons: [f32; 4],
    screen: [f32; 4],
}

// Private snapshot: Renderer retains the SDL window/video subsystem until all
// GPU resources and the instance are dropped. Never calls SDL from GPU threads.
#[derive(Debug)]
struct SdlDisplayHandle(RawDisplayHandle);

// SAFETY: sharing/copying these opaque display values does not access SDL.
// Renderer keeps their owner alive and confines SDL access/destruction to its thread.
unsafe impl Send for SdlDisplayHandle {}
unsafe impl Sync for SdlDisplayHandle {}

impl HasDisplayHandle for SdlDisplayHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        //! Authority: Brief 034, The renderer; cached wgpu 30.0.2, InstanceDescriptor::display.
        // SAFETY: only constructed by Renderer::new from its retained SDL window.
        Ok(unsafe { DisplayHandle::borrow_raw(self.0) })
    }
}

/// Owns the SDL window/display for the lifetime of its GPU resources and instance.
pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    texture: wgpu::Texture,
    sampler: wgpu::Sampler,
    depth: wgpu::TextureView,
    asset: Asset,
    camera: Mat4,
    pub console: Console,
    // Field order drops GPU resources, then the instance, then SDL's window and
    // retained video subsystem (which owns the native display connection).
    _instance: wgpu::Instance,
    window: Window,
}

impl Renderer {
    pub fn new(window: Window) -> Result<Self, String> {
        //! Authority: Brief 034, The renderer / What the launcher does with it.
        let display = SdlDisplayHandle(
            window
                .display_handle()
                .map_err(|error| error.to_string())?
                .as_raw(),
        );
        // wgpu 30 needs the display at instance creation for GLES/Wayland and
        // uses it with the window-only surface target below for every backend.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(display),
        ));
        // SAFETY: window is owned below and dropped after surface; all access
        // remains on SDL's main thread. No handle outlives the native window.
        let surface = unsafe {
            instance.create_surface_unsafe(
                wgpu::SurfaceTargetUnsafe::from_window(&window)
                    .map_err(|error| error.to_string())?,
            )
        }
        .map_err(|error| error.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|error| error.to_string())?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|error| error.to_string())?;
        let (width, height) = window.size_in_pixels();
        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or("console surface has no configuration")?;
        config.format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(wgpu::TextureFormat::is_srgb)
            .ok_or("console requires an sRGB surface")?;
        // Shell owns pacing; Faster must not wait for a display refresh.
        config.present_mode = wgpu::PresentMode::AutoNoVsync;
        surface.configure(&device, &config);
        let asset = Asset::load(MODEL)?;
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("console vertices"),
            contents: bytemuck::cast_slice(&asset.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("console indices"),
            contents: bytemuck::cast_slice(&asset.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("console observations"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("console layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let texture = picture_texture(&device, 1, 1);
        queue.write_texture(
            texture.as_image_copy(),
            &[0, 0, 0, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            texture.size(),
        );
        // Nearest sampling: scene projection does not reconstruct the machine picture.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let bind = picture_bind(&device, &layout, &uniforms, &texture, &sampler);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("console shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("console pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("console pipeline"), layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vertex"), compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Uint32] })] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fragment"), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: config.format, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None, cache: None,
        });
        let depth = depth_texture(&device, width.max(1), height.max(1));
        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            uniforms,
            vertices,
            indices,
            layout,
            bind,
            texture,
            sampler,
            depth,
            asset,
            camera: Mat4::identity(),
            console: Console::default(),
            _instance: instance,
            window,
        })
    }

    pub fn window(&self) -> &Window {
        //! Authority: Brief 034, The renderer.
        &self.window
    }

    pub fn picture(&mut self, frame: &PresentedFrame) -> Result<(), String> {
        //! Authority: Brief 034, What the launcher does with it / What this must not do.
        let width = u32::try_from(frame.width).map_err(|_| "console picture too wide")?;
        let height = u32::try_from(frame.height).map_err(|_| "console picture too high")?;
        let limit = self.device.limits().max_texture_dimension_2d;
        if width == 0
            || height == 0
            || width > limit
            || height > limit
            || frame.width.checked_mul(frame.height) != Some(frame.pixels.len())
        {
            return Err("invalid console picture dimensions/pixels".into());
        }
        if self.texture.width() != width || self.texture.height() != height {
            self.texture = picture_texture(&self.device, width, height);
            self.bind = picture_bind(
                &self.device,
                &self.layout,
                &self.uniforms,
                &self.texture,
                &self.sampler,
            );
        }
        // Copy the already presented RGB8 bytes verbatim. No profile, gamma,
        // interpolation or reconstruction policy belongs to this renderer.
        let mut rgba = Vec::<[u8; 4]>::new();
        rgba.try_reserve_exact(frame.pixels.len())
            .map_err(|error| format!("allocate console picture: {error}"))?;
        rgba.extend(frame.pixels.iter().map(|p| [p[0], p[1], p[2], 255]));
        self.queue.write_texture(
            self.texture.as_image_copy(),
            bytemuck::cast_slice(&rgba),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            self.texture.size(),
        );
        Ok(())
    }

    pub fn draw(&mut self, elapsed: Duration) -> Result<(), String> {
        //! Authority: Brief 034, What the launcher does with it / The renderer.
        let (width, height) = self.window.size_in_pixels();
        if width == 0 || height == 0 {
            return Ok(());
        }
        if (self.config.width, self.config.height) != (width, height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.depth = depth_texture(&self.device, width, height);
        }
        self.console
            .tick(elapsed, self.asset.tray.last().unwrap().0);
        // Front/top view exposes the virtual lid screen and both physical keys.
        self.camera = ultraviolet::projection::rh_yup::perspective_wgpu_dx(
            0.72,
            width as f32 / height as f32,
            0.01,
            4.0,
        ) * Mat4::look_at(
            Vec3::new(0.32, 0.48, 0.59),
            Vec3::new(0.0, 0.045, 0.02),
            Vec3::unit_y(),
        );
        let tray = self.asset.translation(self.console.tray_time);
        let state = self.console.snapshot;
        let uniforms = Uniforms {
            camera: *self.camera.as_array(),
            tray: [tray[0], tray[1], tray[2], 0.0],
            lamps_buttons: [
                f32::from(state.running),
                f32::from(state.reading),
                f32::from(self.console.pressed == Some(Button::Power)),
                f32::from(self.console.pressed == Some(Button::OpenClose)),
            ],
            screen: [
                self.texture.width() as f32 / self.texture.height() as f32,
                4.0 / 3.0,
                0.0,
                0.0,
            ],
        };
        self.queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(output) => output,
            wgpu::CurrentSurfaceTexture::Suboptimal(output) => {
                self.surface.configure(&self.device, &self.config);
                output
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(())
            }
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Validation => {
                return Err("console GPU surface lost or invalid".into())
            }
        };
        let view = output.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("console"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.025,
                            g: 0.030,
                            b: 0.040,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.asset.indices.len() as u32, 0, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(output);
        Ok(())
    }

    pub fn pick(&self, x: f32, y: f32) -> Option<Button> {
        //! Authority: Brief 034, What the launcher does with it; model README, pressable keys.
        // Project actual key triangles; no guessed screen rectangles. Depth
        // against the complete mesh prevents picking a key through the case.
        let (width, height) = self.window.size();
        let point = [
            x / width.max(1) as f32 * 2.0 - 1.0,
            1.0 - y / height.max(1) as f32 * 2.0,
        ];
        let tray = Vec3::from(self.asset.translation(self.console.tray_time));
        let mut closest = 1.0;
        let mut hit = None;
        for triangle in self.asset.indices.as_chunks::<3>().0 {
            let vertices = [
                self.asset.vertices[triangle[0] as usize],
                self.asset.vertices[triangle[1] as usize],
                self.asset.vertices[triangle[2] as usize],
            ];
            let projected = vertices.map(|v| {
                let position =
                    Vec3::from(v.position) + if v.part == 4 { tray } else { Vec3::zero() };
                let clip = self.camera * Vec4::new(position.x, position.y, position.z, 1.0);
                [clip.x / clip.w, clip.y / clip.w, clip.z / clip.w]
            });
            if let Some(depth) = triangle_depth(projected, point) {
                if depth < closest {
                    closest = depth;
                    hit = match vertices[0].part {
                        5 => Some(Button::Power),
                        6 => Some(Button::OpenClose),
                        _ => None,
                    };
                }
            }
        }
        hit
    }
}

fn triangle_depth(v: [[f32; 3]; 3], p: [f32; 2]) -> Option<f32> {
    //! Authority: Brief 034, What the launcher does with it, pressable buttons.
    let [a, b, c] = v;
    let area = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
    if area.abs() < 1e-10 {
        return None;
    }
    let u = ((b[1] - c[1]) * (p[0] - c[0]) + (c[0] - b[0]) * (p[1] - c[1])) / area;
    let w = ((c[1] - a[1]) * (p[0] - c[0]) + (a[0] - c[0]) * (p[1] - c[1])) / area;
    let z = u * a[2] + w * b[2] + (1.0 - u - w) * c[2];
    (u >= 0.0 && w >= 0.0 && u + w <= 1.0 && (0.0..=1.0).contains(&z)).then_some(z)
}

fn picture_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    //! Authority: Brief 034, What this must not do / The renderer.
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("machine picture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn picture_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    texture: &wgpu::Texture,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    //! Authority: Brief 034, The renderer.
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("picture binding"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &texture.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn depth_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    //! Authority: Brief 034, The renderer.
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("console depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

const SHADER: &str = r#"
// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
// Authority: Brief 034, What the launcher does with it / What this must not do.
struct Uniforms { camera: mat4x4<f32>, tray: vec4<f32>, lamps_buttons: vec4<f32>, screen: vec4<f32> }
@group(0) @binding(0) var<uniform> scene: Uniforms;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var picture_sampler: sampler;
struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>, @location(1) uv: vec2<f32>,
    @location(2) colour: vec4<f32>, @location(3) @interpolate(flat) part: u32,
}
@vertex fn vertex(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>, @location(3) colour: vec4<f32>, @location(4) part: u32) -> Output {
    var p = position;
    if part == 4u { p += scene.tray.xyz; }
    if part == 5u { p.z -= 0.001 * scene.lamps_buttons.z; }
    if part == 6u { p.z -= 0.001 * scene.lamps_buttons.w; }
    return Output(scene.camera * vec4(p, 1.0), normal, uv, colour, part);
}
@fragment fn fragment(input: Output) -> @location(0) vec4<f32> {
    if input.part == 1u {
        var uv = input.uv;
        let ratio = scene.screen.x / scene.screen.y;
        if ratio > 1.0 { uv.y = (uv.y - 0.5) * ratio + 0.5; }
        else { uv.x = (uv.x - 0.5) / ratio + 0.5; }
        if any(uv < vec2(0.0)) || any(uv > vec2(1.0)) || scene.lamps_buttons.x == 0.0 {
            return vec4(0.0, 0.0, 0.0, 1.0);
        }
        // Unlit texel, sRGB decode/encode only: glass must not tint scanout.
        return textureSampleLevel(picture, picture_sampler, uv, 0.0);
    }
    if input.part == 2u { return vec4(vec3(1.0, 0.0, 0.0) * (0.015 + 0.985 * scene.lamps_buttons.x), 1.0); }
    if input.part == 3u { return vec4(vec3(0.0, 1.0, 0.0) * (0.015 + 0.985 * scene.lamps_buttons.y), 1.0); }
    let light = 0.35 + 0.65 * max(dot(normalize(input.normal), normalize(vec3(-0.4, 0.9, 0.6))), 0.0);
    return vec4(input.colour.rgb * light, 1.0);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn lamps_follow_machine_and_disc_changes_open_tray() {
        //! Authority: Brief 034, What the launcher does with it;
        //! FZ-1 service manual, sections 1-2 (indicator colours), 1-3 (indicator meanings).
        // Synthetic observations/medium only: no core execution or drive needed.
        let shader = naga::front::wgsl::parse_str(SHADER).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&shader)
        .unwrap();
        let mut console = Console::default();
        console.observe(Snapshot::default());
        assert!(!console.snapshot.running && !console.snapshot.reading);
        assert!(!console.tray_open);
        let activity = Activity::default();
        activity.mounted();
        console.observe(activity.snapshot(true));
        assert!(console.snapshot.running);
        assert!(!console.snapshot.reading);
        assert!(console.tray_open);
        console.press(Button::OpenClose);
        console.release();
        assert!(!console.tray_open);
        let mut medium = activity.watch(Cursor::new([0x12, 0x34]));
        activity.begin_quantum();
        assert_eq!(medium.read(&mut []).unwrap(), 0);
        assert!(!activity.snapshot(true).reading);
        assert_eq!(activity.medium_reads(), MediumReads::default());
        let mut byte = [0];
        assert_eq!(medium.read(&mut byte).unwrap(), 1);
        assert_eq!(byte, [0x12]);
        assert_eq!(activity.medium_reads(), MediumReads { calls: 1, bytes: 1 });
        console.observe(activity.snapshot(true));
        assert!(console.snapshot.running && console.snapshot.reading);
        assert!(!console.tray_open);
        console.observe(activity.snapshot(false));
        assert!(!console.snapshot.running && !console.snapshot.reading);
        console.observe(Snapshot {
            running: false,
            reading: true,
            ..activity.snapshot(false)
        });
        assert!(!console.snapshot.reading);
        activity.begin_quantum();
        console.observe(activity.snapshot(true));
        assert!(console.snapshot.running && !console.snapshot.reading);
        activity.mounted();
        console.observe(activity.snapshot(true));
        assert!(console.tray_open);
        console.observe(activity.snapshot(true));
        assert!(console.tray_open);
        let asset = Asset::load(MODEL).unwrap();
        let duration = asset.tray.last().unwrap().0;
        console.tick(Duration::from_secs_f32(duration / 2.0), duration);
        let halfway = asset.translation(console.tray_time);
        assert!(halfway[2] > 0.0 && halfway[2] < 0.13);
        console.tick(Duration::from_secs(10), duration);
        let open = asset.translation(console.tray_time);
        assert!((open[2] - 0.13).abs() < 1e-5);
        console.press(Button::OpenClose);
        console.tick(Duration::from_secs(10), duration);
        assert_eq!(asset.translation(console.tray_time), [0.0; 3]);
        console.press(Button::Power);
        assert!(console.snapshot.running); // Observation, not a fictitious core switch.
        console.release();
        assert_eq!(console.pressed, None);
        let ready = asset.vertices.iter().find(|v| v.part == 2).unwrap().colour;
        let access = asset.vertices.iter().find(|v| v.part == 3).unwrap().colour;
        assert!(ready[0] > ready[1] && ready[0] > ready[2]);
        assert!(access[1] > access[0] && access[1] > access[2]);
        let screen: Vec<_> = asset.vertices.iter().filter(|v| v.part == 1).collect();
        assert!(screen.iter().any(|v| v.uv == [0.0, 0.0]));
        assert!(screen.iter().any(|v| v.uv == [1.0, 1.0]));
        let mut initial = Console::default();
        initial.observe(Snapshot {
            running: true,
            disc_revision: 99,
            reading: false,
        });
        assert!(!initial.tray_open);
    }

    #[test]
    fn picking_uses_triangle_coverage_and_depth() {
        //! Authority: Brief 034, What the launcher does with it, pressable buttons.
        let triangle = [[-1.0, -1.0, 0.4], [1.0, -1.0, 0.4], [0.0, 1.0, 0.4]];
        assert!((triangle_depth(triangle, [0.0, 0.0]).unwrap() - 0.4).abs() < 1e-6);
        assert_eq!(triangle_depth(triangle, [0.9, 0.9]), None);
        assert_eq!(triangle_depth([[0.0; 3]; 3], [0.0; 2]), None);
    }
}
