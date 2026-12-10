use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

use crate::{AxmolApp, capture, selftest, viewport};

#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::native_menu;

fn desktop_options(background_capture: bool) -> eframe::NativeOptions {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([720.0, 480.0])
            .with_title("AXMol")
            .with_visible(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if background_capture {
        // Capture mode: create the window without stealing focus.
        options.viewport.active = Some(false);
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|builder| {
                use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS as _};
                builder.with_activate_ignoring_other_apps(false);
                builder.with_activation_policy(ActivationPolicy::Accessory);
            }));
        }
    }
    options
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let mut shot: Option<PathBuf> = None;
    let mut open: Option<String> = None;
    let mut run: Vec<String> = Vec::new();
    let mut cpu_viewport = false;
    let mut capture_foreground = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                shot = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--capture-foreground" => {
                capture_foreground = true;
                i += 1;
            }
            "--open" if i + 1 < args.len() => {
                open = Some(args[i + 1].clone());
                i += 2;
            }
            "--run" if i + 1 < args.len() => {
                run.push(args[i + 1].clone());
                i += 2;
            }
            "--cpu-viewport" => {
                cpu_viewport = true;
                i += 1;
            }
            "--selftest" => {
                // Compare the mechanics sheet against this binary's own
                // behaviour and stop: no window, no device, nothing run
                // besides ourselves.
                let checks = selftest::run();
                print!("{}", selftest::report(&checks));
                let failed = checks
                    .iter()
                    .filter(|c| c.status == selftest::Status::Fail)
                    .count();
                std::process::exit(i32::from(failed != 0));
            }
            _ => i += 1,
        }
    }

    let background_capture = shot.is_some() && !capture_foreground;
    let mut opts = desktop_options(background_capture);
    let occluded_frames = capture::observe_occlusion(&mut opts.wgpu_options);

    let (sender, receiver) = mpsc::channel();
    let capture_window = shot.is_some();
    let (startup_failure, startup_errors) = mpsc::channel();
    eframe::run_native(
        "AXMol",
        opts,
        Box::new(move |cc| {
            let mut app =
                AxmolApp::new_empty(shot, run, capture_window.then_some(sender), occluded_frames);
            app.load_color_history(capture_window);
            if !open.as_deref().is_some_and(|path| {
                let path = Path::new(path);
                axmol_io::is_fasta_path(path) || axmol_io::GraphFormat::from_path(path).is_some()
            }) {
                app.load_demo();
            }
            if !cpu_viewport {
                let viewport = cc
                    .wgpu_render_state
                    .clone()
                    .ok_or_else(|| "eframe did not provide a wgpu render state".to_owned())
                    .and_then(viewport::Viewport::with_gpu);
                match viewport {
                    Ok(viewport) => {
                        app.viewport = viewport;
                        app.say("molecular viewport: wgpu");
                        if open.is_none() {
                            app.set_initial_representation();
                        }
                    }
                    Err(error) => app.say(format!("using CPU viewport: {error}")),
                }
            }
            if let Some(p) = open {
                app.startup_failure = Some(startup_failure);
                app.queue_startup(PathBuf::from(p))?;
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if !background_capture {
                match native_menu::NativeMenu::install(cc) {
                    Ok(menu) => app.native_menu = Some(menu),
                    Err(error) => app.say(format!("native menu unavailable: {error}")),
                }
            }
            Ok(Box::new(app))
        }),
    )?;
    if let Ok(error) = startup_errors.try_recv() {
        return Err(error.into());
    }
    if capture_window {
        receiver
            .try_recv()
            .map_err(|_| "window closed before screenshot completed")??;
    }
    Ok(())
}
