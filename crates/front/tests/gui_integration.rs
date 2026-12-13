// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! End-to-end integration tests across the four ported GUI milestones:
//! foundations, core lifecycle & presentation, disc swap & NVRAM persistence,
//! and library/settings/automation.

use std::num::NonZeroU64;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui;
use retro3do_core::memory::Device as MemDevice;
use retro3do_core::profile::Profile;
use retro3do_front::gui::app::{GuiApp, View};
use retro3do_front::gui::config::Config;
use retro3do_front::image::SECTOR_BYTES;
use retro3do_front::shell::Speed;

struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(tag: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let path = PathBuf::from(home).join("ai-scratch").join(format!(
            "retro3do-int-{tag}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("create scratch dir");
        Self(path)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn build_library_config(root: &std::path::Path) -> Config {
    let mut cfg = Config::with_defaults();
    cfg.games_dir = root.join("games");
    cfg.media_dir = root.join("media");
    cfg.bios_dir = root.join("bios");
    cfg.saves_dir = root.join("saves");
    cfg.configured = true;
    for dir in [&cfg.games_dir, &cfg.media_dir, &cfg.bios_dir] {
        std::fs::create_dir_all(dir).expect("create library dir");
    }
    std::fs::write(cfg.bios_dir.join("panafz10.bin"), retro3do_core::rom::IMAGE)
        .expect("write BIOS");
    std::fs::write(
        cfg.games_dir.join("Saga (Disc 1).iso"),
        [0x11u8; SECTOR_BYTES],
    )
    .expect("write disc 1");
    std::fs::write(
        cfg.games_dir.join("Saga (Disc 2).iso"),
        [0x22u8; SECTOR_BYTES],
    )
    .expect("write disc 2");
    cfg
}

#[test]
fn library_multidisc_launch_wires_disc_swap_and_nvram_persistence() {
    let scratch = ScratchDir::new("multidisc-nvram");
    let cfg = build_library_config(&scratch.0);

    let mut app = GuiApp::new(None, cfg.clone());
    assert_eq!(app.state.view, View::Machine);
    assert_eq!(app.games.len(), 2, "the folded title and the built-in demo");
    assert_eq!(app.games[0].discs.len(), 2);

    // Launching a folded multi-disc library entry must populate the full
    // multi-disc playlist on the runner, not just disc 1.
    app.launch_game(0, true);
    assert!(app.state.running, "status: {}", app.state.status);
    assert_eq!(app.state.view, View::Playing);
    let (discs, mounted) = app.disc_queue();
    assert_eq!(discs.len(), 2);
    assert_eq!(mounted, Some(0));

    // Mutate NVRAM, then swap to disc 2 and verify both disc swap and NVRAM save.
    app.state
        .machine_mut()
        .board
        .chips
        .slowbus
        .write(MemDevice::Nvram, 4 << 2, 0xAB);
    assert!(app.swap_next_disc().expect("swap to disc 2"));
    assert_eq!(app.disc_queue().1, Some(1));
    assert!(app.nvram_path().is_file());
    assert_eq!(std::fs::read(app.nvram_path()).unwrap()[4], 0xAB);

    // Mutate another byte, power off, then boot a fresh GuiApp and confirm NVRAM restores.
    app.state
        .machine_mut()
        .board
        .chips
        .slowbus
        .write(MemDevice::Nvram, 5 << 2, 0xCD);
    app.power_off();
    assert!(!app.state.running);

    let mut relaunched = GuiApp::new(None, cfg);
    relaunched.launch_game(0, true);
    assert!(relaunched.state.running);
    assert_eq!(relaunched.state.machine().nvram()[4], 0xAB);
    assert_eq!(relaunched.state.machine().nvram()[5], 0xCD);
}

#[test]
fn boot_flag_inserts_multidisc_game_without_powering_on() {
    let scratch = ScratchDir::new("boot-flag");
    let mut cfg = build_library_config(&scratch.0);
    cfg.boot = Some(0);

    let app = GuiApp::new(None, cfg);
    assert_eq!(app.selected, Some(0));
    assert!(!app.state.running);
    assert!(app.state.disc.is_some());
    assert_eq!(app.state.disc_paths.len(), 2);
}

#[test]
fn script_pad_action_reaches_madam_player_bus_and_settings_scale_survives_boot() {
    let scratch = ScratchDir::new("script-and-settings");
    let cfg = build_library_config(&scratch.0);
    let mut app = GuiApp::new(None, cfg);

    // Apply smoothing + 3x 3D resolution via settings, then boot and render a
    // frame: the choice must survive the power-on.
    app.cfg.smooth = true;
    app.cfg.resolution_3d = 3;
    app.cfg.cpu_scale = 150;
    app.apply_video_settings();
    assert_eq!(app.state.profile, Profile::Optimised);
    assert_eq!(app.state.scale, 3);
    assert_eq!(app.state.speed, Speed::Faster);

    app.launch_game(0, true);
    assert!(app.state.running);
    assert_eq!(app.state.machine().profile(), Profile::Optimised);

    // Drive a scripted pad press and push it onto MADAM's player bus.
    let ctx = egui::Context::default();
    app.set_script("0:pad:A");
    app.run_script(&ctx);
    app.state.keyboard_mask = GuiApp::read_keyboard_mask(&ctx) | app.script_pad;
    let count = app.push_pads().expect("push scripted pad to player bus");
    assert!(count >= 1);
    assert!(
        app.state.runner.pad.fire_1,
        "scripted pad:A must set fire_1"
    );

    // Step until a frame is published and verify fallback presentation succeeds.
    let mut framed = false;
    for _ in 0..1500 {
        if app.state.step_machine().expect("step machine") {
            framed = true;
            break;
        }
    }
    assert!(framed, "machine should produce a frame");
    assert!(app.state.poll_frame(&ctx, None));
    assert!(app.state.textures.picture_live);
}

#[test]
fn headless_runner_captures_frame_with_shared_machine_construction() {
    let scratch = ScratchDir::new("headless-capture");
    let rom = scratch.0.join("diag.bin");
    let disc = scratch.0.join("dummy.iso");
    let out = scratch.0.join("frames");
    std::fs::write(&rom, retro3do_core::rom::IMAGE).expect("write rom");
    std::fs::write(&disc, [0u8; SECTOR_BYTES]).expect("write iso");

    let mut options = retro3do_front::shell::Options::new(Profile::Original);
    options.speed = Speed::Faster;
    options.scale = 1;
    retro3do_front::headless::run(&rom, &disc, &out, NonZeroU64::new(1), options)
        .expect("headless capture should succeed");

    let ppm = out.join("frame-000001.ppm");
    assert!(ppm.is_file(), "expected {}", ppm.display());
    let bytes = std::fs::read(&ppm).expect("read ppm");
    assert!(bytes.starts_with(b"P6\n"), "capture must be binary PPM");
}

#[test]
fn launcher_grid_renders_real_and_procedural_art_headlessly() {
    let scratch = ScratchDir::new("launcher-grid");
    let mut cfg = Config::with_defaults();
    cfg.games_dir = scratch.0.join("games");
    cfg.media_dir = scratch.0.join("media");
    cfg.bios_dir = scratch.0.join("bios");
    cfg.saves_dir = scratch.0.join("saves");
    cfg.configured = true;
    for dir in [&cfg.games_dir, &cfg.media_dir.join("box2d"), &cfg.bios_dir] {
        std::fs::create_dir_all(dir).expect("create dir");
    }
    std::fs::write(cfg.bios_dir.join("panafz10.bin"), retro3do_core::rom::IMAGE)
        .expect("write BIOS");

    // 1) Real-art game: use a real 3DO scan from RetroMedia if present, else a vivid synthetic cover.
    std::fs::write(cfg.games_dir.join("Alone in the Dark (USA).chd"), b"x").unwrap();
    let real_cover_dst = cfg
        .media_dir
        .join("box2d")
        .join("Alone in the Dark (USA).png");
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let real_scan = PathBuf::from(&home)
        .join("StudioProjects/RetroMedia/media/3do/box2d/Alone in the Dark (USA).png");
    if real_scan.is_file() {
        std::fs::copy(&real_scan, &real_cover_dst).expect("copy real cover");
    } else {
        let mut img = image::RgbaImage::from_pixel(270, 380, image::Rgba([24, 96, 178, 255]));
        for y in 40..120 {
            for x in 30..240 {
                img.put_pixel(x, y, image::Rgba([235, 195, 55, 255]));
            }
        }
        img.save(&real_cover_dst).expect("save synthetic cover");
    }

    // 2) Second real-art game if available in RetroMedia.
    let doom_scan =
        PathBuf::from(&home).join("StudioProjects/RetroMedia/media/3do/box2d/Doom (USA).png");
    if doom_scan.is_file() {
        std::fs::write(cfg.games_dir.join("Doom (USA).chd"), b"x").unwrap();
        std::fs::copy(
            &doom_scan,
            cfg.media_dir.join("box2d").join("Doom (USA).png"),
        )
        .expect("copy doom cover");
    }

    // 3) Procedural-fallback single-disc game (no cover file).
    std::fs::write(cfg.games_dir.join("Star Control II (USA).chd"), b"x").unwrap();

    // 4) Procedural-fallback multi-disc game (no cover file).
    std::fs::write(
        cfg.games_dir
            .join("Wing Commander III (USA) (Disc 1 of 4).chd"),
        b"x",
    )
    .unwrap();
    std::fs::write(
        cfg.games_dir
            .join("Wing Commander III (USA) (Disc 2 of 4).chd"),
        b"x",
    )
    .unwrap();

    let mut app = GuiApp::new(None, cfg);
    app.selected = Some(0);
    assert!(app.games.len() >= 3);

    let width = 960u32;
    let height = 560u32;
    let ctx = egui::Context::default();
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = retro3do_front::gui::app::BG;
    ctx.set_visuals(visuals);

    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width as f32, height as f32),
        )),
        ..Default::default()
    };

    // Run two frames so fonts and cover textures settle.
    let mut out1 = ctx.run_ui(raw.clone(), |ui| {
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).fill(retro3do_front::gui::app::BG))
            .show(ui, |ui| app.view_launcher(ui));
    });
    assert_eq!(app.cover_cache.len(), app.games.len());

    let mut out2 = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).fill(retro3do_front::gui::app::BG))
            .show(ui, |ui| app.view_launcher(ui));
    });

    // Render offscreen via headless wgpu if an adapter is available.
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .or_else(|_| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
            ..Default::default()
        }))
    });

    let Ok(adapter) = adapter else {
        out1.textures_delta.clear();
        out2.textures_delta.clear();
        return;
    };

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("launcher-grid-headless"),
        ..Default::default()
    }))
    .expect("request headless wgpu device");

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = eframe::egui_wgpu::Renderer::new(
        &device,
        format,
        eframe::egui_wgpu::RendererOptions::default(),
    );

    for delta_set in [&out1.textures_delta.set, &out2.textures_delta.set] {
        for (id, deltas) in delta_set {
            for delta in deltas {
                renderer.update_texture(&device, &queue, *id, delta);
            }
        }
    }

    let screen = eframe::egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: 1.0,
    };
    let clipped = ctx.tessellate(out2.shapes.clone(), 1.0);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("launcher-grid-encoder"),
    });
    let user_cmds = renderer.update_buffers(&device, &queue, &mut encoder, &clipped, &screen);

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("launcher-grid-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());

    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("launcher-grid-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 14.0 / 255.0,
                        g: 14.0 / 255.0,
                        b: 20.0 / 255.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let mut pass = pass.forget_lifetime();
        renderer.render(&mut pass, &clipped, &screen);
    }

    let bytes_per_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("launcher-grid-readback"),
        size: u64::from(bytes_per_row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );

    queue.submit(
        user_cmds
            .into_iter()
            .chain(std::iter::once(encoder.finish())),
    );

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv().unwrap().expect("map readback buffer");

    let mapped = slice.get_mapped_range().expect("map range");
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height as usize {
        let src = y * bytes_per_row as usize;
        let dst = y * (width as usize * 4);
        pixels[dst..dst + width as usize * 4]
            .copy_from_slice(&mapped[src..src + width as usize * 4]);
    }
    drop(mapped);
    readback.unmap();

    out1.textures_delta.clear();
    out2.textures_delta.clear();

    // Verify rendered frame is non-blank (has red 3DO accents/selection + bright ink/art).
    let non_bg = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 60 || p[1] > 60 || p[2] > 60)
        .count();
    assert!(
        non_bg > 5_000,
        "expected visible launcher grid artwork/UI, got only {non_bg} non-bg pixels"
    );

    if let Ok(shot_path) = std::env::var("RETRO3DO_LAUNCHER_SHOT") {
        let path = PathBuf::from(shot_path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create shot parent dir");
        }
        image::save_buffer(
            &path,
            &pixels,
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .expect("save launcher grid screenshot");
    }
}

#[test]
fn gui_survives_outside_internal_target_scanout_and_presents_native_frame() {
    use retro3do_core::{machine::Device as _, madam::ccb::Flags, memory::MADAM_ADDR};

    let scratch = ScratchDir::new("gui-external-scanout");
    let cfg = build_library_config(&scratch.0);
    let mut app = GuiApp::new(None, cfg);
    app.cfg.smooth = true;
    app.cfg.resolution_3d = 2;
    app.apply_video_settings();
    // Boot a branch-in-place ROM through the real GUI power-on path so the
    // CPU does not overwrite our test VDL/CEL setup (Opera ARM60 is big-endian).
    app.state
        .power_on_bytes(&0xeaff_fffe_u32.to_be_bytes(), None)
        .expect("power on branch-in-place ROM");
    assert!(app.state.running);
    assert_eq!(app.state.machine().profile(), Profile::Optimised);

    // Program a valid CEL into FRAME (0x0020_4000) so the internal enhancement
    // surface is populated, then point the VDL at an external framebuffer
    // (0x0021_0000) outside FRAME.
    let put = |app: &mut GuiApp, addr: u32, word: u32| {
        app.state.machine_mut().write(addr, &word.to_be_bytes());
    };
    const CCB: u32 = 0x0020_1000;
    const SOURCE: u32 = 0x0020_2000;
    const READ: u32 = 0x0020_3000;
    const FRAME: u32 = 0x0020_4000;
    let flags = Flags::LAST
        | Flags::NPABS
        | Flags::SPABS
        | Flags::PPABS
        | Flags::LDSIZE
        | Flags::LDPRS
        | Flags::LDPPMP
        | Flags::CCBPRE
        | Flags::YOXY
        | Flags::ACW
        | Flags::ACCW
        | Flags::NOBLK;
    for (i, word) in [
        flags,
        0,
        SOURCE,
        0,
        0,
        0,
        1 << 20,
        0,
        0,
        1 << 16,
        0,
        0,
        0x1f00_1f00,
        0x56,
        0x1000,
    ]
    .into_iter()
    .enumerate()
    {
        put(&mut app, CCB + i as u32 * 4, word);
    }
    put(&mut app, CCB + 24, 1 << 19);
    put(&mut app, CCB + 52, 0x16);
    put(&mut app, CCB + 56, 0x1003);
    put(&mut app, SOURCE, 0x7c00_03e0);
    put(&mut app, SOURCE + 4, 0x001f_4210);
    for (offset, word) in [
        (0x110, 0x2000_0000),
        (0x130, 0x1414),
        (0x134, 1),
        (0x138, READ),
        (0x13c, FRAME),
        (0x5a4, CCB),
        (0x100, 0),
    ] {
        put(&mut app, MADAM_ADDR + offset, word);
    }
    assert!(
        app.state.machine().internal_cel_frame().unwrap().is_some(),
        "internal CEL surface should be populated before scanout"
    );

    // Point VDL at 0x0021_0000 (outside FRAME) with flat background RGB(12, 34, 56).
    for (address, word) in [
        (0x0020_0100, 16),
        (0x0020_010c, 0x0020_0200),
        (0x0020_0200, (1 << 21) | (3 << 15) | (2 << 9)),
        (0x0020_0204, 0x0021_0000),
        (0x0020_0208, 0x0021_0000),
        (0x0020_020c, 0x0020_0100),
        (0x0020_0210, 0xe00c_2238),
        (0x0020_0214, 0xc000_0020),
    ] {
        put(&mut app, address, word);
    }
    put(&mut app, MADAM_ADDR + 0x584, 0x0020_0100);
    put(&mut app, MADAM_ADDR + 8, 1 << 13);

    // Advance the GUI state until a frame completes. Must NOT hard-fail.
    let mut completed = false;
    for _ in 0..80 {
        if app
            .state
            .step_machine()
            .expect("GUI step_machine must survive outside-internal-target scanout")
        {
            completed = true;
            break;
        }
    }
    assert!(completed, "machine should complete a frame");
    assert!(app.state.running, "GUI must remain running after fallback");
    assert!(matches!(
        app.state.machine().internal_cel_frame(),
        Err(retro3do_core::madam::internal::Error::Source(
            "previous scanout outside internal target"
        ))
    ));

    let ctx = egui::Context::default();
    assert!(
        app.state.poll_frame(&ctx, None),
        "poll_frame must present the native fallback picture"
    );
    assert!(app.state.textures.picture_live);
    assert_eq!(app.state.textures.frame_size, [320, 480]);
    assert_eq!(
        &app.state.textures.rgba_scratch[0..4],
        &[12, 34, 56, 255],
        "presented native fallback pixels must match the VDL background"
    );
}

#[test]
fn launcher_grid_to_machine_load_respects_retimed_pace_and_boots() {
    let scratch = ScratchDir::new("launcher-to-machine");
    let cfg = build_library_config(&scratch.0);
    let mut app = GuiApp::new(None, cfg);
    app.state.view = View::Launcher;

    // 1) Render the visual cover-art grid and verify cover texture caching.
    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 600.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        app.view_launcher(ui);
    });
    out.textures_delta.clear();
    assert_eq!(app.cover_cache.len(), app.games.len());

    // 2) Transition from launcher -> 3D case -> insert disc into machine.
    app.open_case(0);
    app.state.view = View::Machine;
    assert_eq!(app.machine.case_open, Some(0));
    app.machine_insert(0);
    assert_eq!(app.machine.case_open, None);
    assert!(app.machine.load.is_some());

    // 3) Under the retimed animation constants, 3 seconds must not finish
    // the full eject + place + close + spin-up sequence.
    for _ in 0..60 {
        app.animate_machine(0.05);
    }
    assert!(
        app.machine.load.is_some(),
        "retimed load sequence should still be in progress at 3s"
    );

    // 4) Continuing to advance completes the load and powers on the game.
    for _ in 0..400 {
        app.animate_machine(0.05);
        if app.machine.load.is_none() {
            break;
        }
    }
    assert!(app.machine.load.is_none(), "load must complete");
    // The disc is read off the UI thread; finish that read here.
    app.complete_pending_boot();
    assert!(app.state.running, "machine must be running after load");
    // The console holds the view while the drive spins up and the ACCESS
    // lamp hunts; the picture takes over once the machine has drawn one.
    assert_eq!(app.state.view, View::Machine);
    app.state.textures.picture_live = true;
    for _ in 0..80 {
        app.animate_machine(0.05);
    }
    assert_eq!(app.state.view, View::Playing);
}

#[test]
fn headless_gui_scans_real_library_and_renders_launcher() {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let library = PathBuf::from(&home).join("3do-library");
    if !library.is_dir() {
        return;
    }
    let scratch = ScratchDir::new("real-library");
    let conf = scratch.0.join("launcher.conf");
    let cfg = Config::from_args_at(
        ["--library".to_string(), library.display().to_string()].into_iter(),
        &conf,
    )
    .expect("from_args_at on ~/3do-library");
    let mut app = GuiApp::new(None, cfg);
    app.settings_path = conf;
    assert_eq!(app.state.view, View::Machine);
    assert!(
        app.games.len() >= 11,
        "expected >= 11 folded titles in ~/3do-library, got {}",
        app.games.len()
    );
    assert!(
        app.bioses.len() >= 10,
        "expected >= 10 BIOS images in ~/3do-library, got {}",
        app.bioses.len()
    );
    assert_eq!(app.bios_choice.as_deref(), Some("panafz1"));
    assert!(app
        .state
        .rom
        .as_ref()
        .is_some_and(|p| p.ends_with("panafz1.bin")));

    app.state.view = View::Launcher;
    app.selected = Some(0);

    let width = 960u32;
    let height = 640u32;
    let ctx = egui::Context::default();
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = retro3do_front::gui::app::BG;
    ctx.set_visuals(visuals);
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width as f32, height as f32),
        )),
        ..Default::default()
    };
    let mut out1 = ctx.run_ui(raw.clone(), |ui| {
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).fill(retro3do_front::gui::app::BG))
            .show(ui, |ui| app.view_launcher(ui));
    });
    let mut out2 = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).fill(retro3do_front::gui::app::BG))
            .show(ui, |ui| app.view_launcher(ui));
    });
    assert_eq!(app.cover_cache.len(), app.games.len());

    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .or_else(|_| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
            ..Default::default()
        }))
    });
    let Ok(adapter) = adapter else {
        out1.textures_delta.clear();
        out2.textures_delta.clear();
        return;
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("real-library-headless"),
        ..Default::default()
    }))
    .expect("request headless wgpu device");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = eframe::egui_wgpu::Renderer::new(
        &device,
        format,
        eframe::egui_wgpu::RendererOptions::default(),
    );
    for delta_set in [&out1.textures_delta.set, &out2.textures_delta.set] {
        for (id, deltas) in delta_set {
            for delta in deltas {
                renderer.update_texture(&device, &queue, *id, delta);
            }
        }
    }
    let screen = eframe::egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: 1.0,
    };
    let clipped = ctx.tessellate(out2.shapes.clone(), 1.0);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("real-library-encoder"),
    });
    let user_cmds = renderer.update_buffers(&device, &queue, &mut encoder, &clipped, &screen);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("real-library-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("real-library-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 14.0 / 255.0,
                        g: 14.0 / 255.0,
                        b: 20.0 / 255.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let mut pass = pass.forget_lifetime();
        renderer.render(&mut pass, &clipped, &screen);
    }
    let bytes_per_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("real-library-readback"),
        size: u64::from(bytes_per_row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(
        user_cmds
            .into_iter()
            .chain(std::iter::once(encoder.finish())),
    );
    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv().unwrap().expect("map readback buffer");
    let mapped = slice.get_mapped_range().expect("map range");
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height as usize {
        let src = y * bytes_per_row as usize;
        let dst = y * (width as usize * 4);
        pixels[dst..dst + width as usize * 4]
            .copy_from_slice(&mapped[src..src + width as usize * 4]);
    }
    drop(mapped);
    readback.unmap();
    out1.textures_delta.clear();
    out2.textures_delta.clear();

    if let Ok(shot_path) = std::env::var("RETRO3DO_REAL_LIBRARY_SHOT") {
        let path = PathBuf::from(shot_path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create shot parent dir");
        }
        image::save_buffer(
            &path,
            &pixels,
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .expect("save real library screenshot");
    }
}
