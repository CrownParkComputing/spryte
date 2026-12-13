// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Render the machine view offscreen, to PNG, without opening a window.
//!
//! `machine_shot OUT_DIR [W H]`
//!
//! Writes `machine.png` — the console on its table as the app opens on it —
//! and `shelf.png`, the library the corner button reaches. The 3D console is
//! drawn by the same renderer the windowed path uses; only the framebuffer
//! this is put in is different.

use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use retro3do_front::gui::app::GuiApp;
use retro3do_front::gui::config::Config;
use retro3do_front::shell::Machine as _;

fn block<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// The library the machine shows, with one title on it.
fn scratch_library() -> std::path::PathBuf {
    let root = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
        .join("ai-scratch")
        .join("machine-shot");
    let games = root.join("games");
    let media = root.join("media");
    let bios = root.join("bios");
    let saves = root.join("saves");
    for dir in [&games, &media, &bios, &saves] {
        std::fs::create_dir_all(dir).unwrap();
    }
    if !bios.join("panafz10.bin").exists() {
        std::fs::write(bios.join("panafz10.bin"), retro3do_core::rom::IMAGE).unwrap();
    }
    if !games.join("Saga (Disc 1).iso").exists() {
        std::fs::write(games.join("Saga (Disc 1).iso"), [0x11u8; 2048]).unwrap();
    }
    root
}

/// Paint one egui frame into an offscreen texture and write it out as PNG.
fn capture(
    path: &std::path::Path,
    state: &egui_wgpu::RenderState,
    ctx: &egui::Context,
    output: egui::FullOutput,
    textures: &[(egui::TextureId, egui::epaint::ImageDelta)],
    size: (u32, u32),
) {
    let device = &state.device;
    let queue = &state.queue;
    let (width, height) = size;
    let descriptor = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: 1.0,
    };
    let primitives = ctx.tessellate(output.shapes, 1.0);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("machine-shot"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let padded = (width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("machine-shot-read"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut renderer = state.renderer.write();
        for (id, delta) in textures {
            renderer.update_texture(device, queue, *id, delta);
        }
        renderer.update_buffers(device, queue, &mut encoder, &primitives, &descriptor);
    }
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("machine-shot-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.02,
                            g: 0.02,
                            b: 0.03,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        let renderer = state.renderer.write();
        renderer.render(&mut pass, &primitives, &descriptor);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
    let data = buffer.slice(..).get_mapped_range().unwrap();
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = row as usize * padded as usize;
        pixels.extend_from_slice(&data[start..start + (width * 4) as usize]);
    }
    drop(data);
    buffer.unmap();
    image::save_buffer(
        path,
        &pixels,
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    println!("shot {}", path.display());
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let out = args
        .get(1)
        .ok_or("usage: machine_shot OUT_DIR [W H]")?
        .clone();
    let width: u32 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1280);
    let height: u32 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(800);
    std::fs::create_dir_all(&out).map_err(|error| error.to_string())?;

    let instance = wgpu::Instance::default();
    let adapter = block(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .map_err(|error| error.to_string())?;
    let (device, queue) = block(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map_err(|error| error.to_string())?;
    let renderer = egui_wgpu::Renderer::new(
        &device,
        wgpu::TextureFormat::Rgba8Unorm,
        egui_wgpu::RendererOptions::default(),
    );
    let state = egui_wgpu::RenderState {
        adapter: adapter.clone(),
        available_adapters: vec![adapter],
        instance,
        device: device.clone(),
        queue: queue.clone(),
        target_format: wgpu::TextureFormat::Rgba8Unorm,
        renderer: Arc::new(egui::mutex::RwLock::new(renderer)),
        surface_config: egui_wgpu::SurfaceConfig::LOW_LATENCY,
    };

    let root = scratch_library();
    let mut cfg = Config::with_defaults();
    cfg.games_dir = root.join("games");
    cfg.media_dir = root.join("media");
    cfg.bios_dir = root.join("bios");
    cfg.saves_dir = root.join("saves");
    cfg.configured = true;
    let mut app = GuiApp::new(None, cfg);

    let ctx = egui::Context::default();
    // The windowed path sets these from the creation context; there is none
    // here, so the capture sets them itself.
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = retro3do_front::gui::app::BG;
    visuals.window_fill = retro3do_front::gui::app::PANEL;
    ctx.set_visuals(visuals);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_max(
            egui::pos2(0.0, 0.0),
            egui::pos2(width as f32, height as f32),
        )),
        // The machine's opening show runs on the frame clock: without a real
        // frame time the console would never come out of its carton.
        predicted_dt: 1.0 / 30.0,
        ..egui::RawInput::default()
    };
    // The opening show has to play out before the console is standing on the
    // table with its drawer out.
    let mut output = None;
    let mut textures: Vec<(egui::TextureId, egui::epaint::ImageDelta)> = Vec::new();
    for _ in 0..240 {
        let frame = ctx.run_ui(input.clone(), |ui| {
            app.view_machine_with(ui, Some(&state));
        });
        for (id, deltas) in frame.textures_delta.set.iter() {
            for delta in deltas {
                textures.push((*id, delta.clone()));
            }
        }
        output = Some(frame);
    }
    let output = output.expect("a frame");
    capture(
        &std::path::Path::new(&out).join("machine.png"),
        &state,
        &ctx,
        output,
        &textures,
        (width, height),
    );

    // The 3D case view with procedural sleeve art via case_art::wrap.
    app.open_case(0);
    let mut case_output = None;
    let mut case_textures = Vec::new();
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let frame = ctx.run_ui(input.clone(), |ui| {
            app.view_machine_with(ui, Some(&state));
        });
        for (id, deltas) in frame.textures_delta.set.iter() {
            for delta in deltas {
                case_textures.push((*id, delta.clone()));
            }
        }
        case_output = Some(frame);
    }
    let case_output = case_output.expect("a case frame");
    capture(
        &std::path::Path::new(&out).join("case.png"),
        &state,
        &ctx,
        case_output,
        &case_textures,
        (width, height),
    );

    // The shelf the corner button reaches.
    let mut app = GuiApp::new(None, {
        let mut cfg = Config::with_defaults();
        cfg.games_dir = root.join("games");
        cfg.media_dir = root.join("media");
        cfg.bios_dir = root.join("bios");
        cfg.saves_dir = root.join("saves");
        cfg.configured = true;
        cfg
    });
    let mut output = None;
    let mut shelf_textures = Vec::new();
    for _ in 0..3 {
        let frame = ctx.run_ui(input.clone(), |ui| {
            app.view_launcher(ui);
        });
        for (id, deltas) in frame.textures_delta.set.iter() {
            for delta in deltas {
                shelf_textures.push((*id, delta.clone()));
            }
        }
        output = Some(frame);
    }
    let output = output.expect("a frame");
    capture(
        &std::path::Path::new(&out).join("shelf.png"),
        &state,
        &ctx,
        output,
        &shelf_textures,
        (width, height),
    );

    // Playing view (4:3 display aspect for a 320x480 woven frame) with the
    // toggleable per-chip Debug window open and clean bottom status bar.
    let mut app = GuiApp::new(None, {
        let mut cfg = Config::with_defaults();
        cfg.games_dir = root.join("games");
        cfg.media_dir = root.join("media");
        cfg.bios_dir = root.join("bios");
        cfg.saves_dir = root.join("saves");
        cfg.configured = true;
        cfg
    });
    let _ = app.state.power_on_bytes(retro3do_core::rom::IMAGE, None);
    for _ in 0..8 {
        let _ = app.state.runner.advance();
    }
    app.state.debug.open = true;
    // Load a 320x480 woven frame into the fallback texture so the capture shows
    // the 4:3 display aspect correction alongside the live Debug window.
    let mut rgba = vec![0u8; 320 * 480 * 4];
    for y in 0..480 {
        for x in 0..320 {
            let idx = (y * 320 + x) * 4;
            let border = !(8..312).contains(&x) || !(16..464).contains(&y);
            rgba[idx] = if border { 180 } else { ((x * 255) / 320) as u8 };
            rgba[idx + 1] = if border { 40 } else { ((y * 255) / 480) as u8 };
            rgba[idx + 2] = if border { 40 } else { 90 };
            rgba[idx + 3] = 255;
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([320, 480], &rgba);
    app.state.textures.fallback_texture =
        Some(ctx.load_texture("retro3do-screen", image, egui::TextureOptions::NEAREST));
    app.state.textures.frame_size = [320, 480];
    app.state.textures.picture_live = true;
    app.state.debug.host.frames_uploaded = 47;
    app.state.debug.host.audio_samples = 34_545;

    let mut debug_output = None;
    let mut debug_textures = Vec::new();
    for _ in 0..3 {
        let frame = ctx.run_ui(input.clone(), |ui| {
            egui::Panel::bottom("status").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(&app.state.status);
                    ui.separator();
                    ui.label(format!("view {:?}", app.state.view));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let _ = ui.selectable_label(app.state.debug.open, "Debug (F10): On");
                    });
                });
            });
            egui::CentralPanel::default().show(ui, |ui| {
                if let Some((tex_id, source)) = app.state.textures.active_texture() {
                    let available = ui.available_size();
                    let display = retro3do_front::gui::app::display_size_4_3(source);
                    let fit = (available / display).min_elem().max(0.1);
                    ui.centered_and_justified(|ui| ui.image((tex_id, display * fit)));
                }
            });
            let stats = app.state.runner.machine.statistics();
            let pc = app.state.runner.machine.program_counter();
            app.state.debug.show(ui.ctx(), stats, pc, None);
        });
        for (id, deltas) in frame.textures_delta.set.iter() {
            for delta in deltas {
                debug_textures.push((*id, delta.clone()));
            }
        }
        debug_output = Some(frame);
    }
    let debug_output = debug_output.expect("a debug frame");
    capture(
        &std::path::Path::new(&out).join("debug.png"),
        &state,
        &ctx,
        debug_output,
        &debug_textures,
        (width, height),
    );
    Ok(())
}
