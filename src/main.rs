#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
mod desk;
mod ui;
use anyhow::{Context, Result, bail};
use eframe::egui;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn data_root(exe: &Path) -> Result<PathBuf> {
    if let Some(dir) = env::var_os("DISPERSION_HOME") {
        return Ok(dir.into());
    }
    if let Some(bundle) = exe.ancestors().nth(3)
        && bundle.extension().is_some_and(|e| e == "app")
    {
        // Finder can launch from a read-only or removable volume. Keep the
        // model in the user's data directory even for a local development build.
        let home = PathBuf::from(env::var_os("HOME").context("Benutzerordner ist unbekannt")?);
        return Ok(home.join("Library/Application Support/Dispersion SPX"));
    }
    Ok(env::current_dir()?)
}

fn run() -> Result<()> {
    let dir = data_root(&env::current_exe()?)?;
    fs::create_dir_all(dir.join("local")).context("Datenordner kann nicht angelegt werden")?;
    env::set_current_dir(&dir)?;
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open("local/dispersion.lock")?;
    guard
        .try_lock()
        .context("Der Datenordner ist bereits in einem anderen Dispersion-Fenster geöffnet.")?;
    let port = env::var("IB_PORT")
        .ok()
        .map(|s| s.parse::<u16>())
        .transpose()?;
    let offline = env::args().any(|a| a == "--offline");
    let state = desk::State::load(port, offline)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()?;
    let _runtime = runtime.enter();
    let engine = desk::Engine::start(state);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Dispersion  ·  SPX")
        .with_inner_size([1380., 900.])
        .with_min_inner_size([990., 620.])
        .with_resizable(true);
    if let Ok(geometry) = env::var("DISPERSION_SIZE")
        && let Some((w, h)) = geometry.split_once('x')
    {
        viewport = viewport.with_inner_size([
            w.parse::<f32>()?.clamp(990., 3600.),
            h.parse::<f32>()?.clamp(620., 2200.),
        ]);
    }
    let opts = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    let res = eframe::run_native(
        "Dispersion",
        opts,
        Box::new(move |cc| Ok(Box::new(ui::Dashboard::new(cc, engine)))),
    );
    if let Err(e) = res {
        bail!("Das native Fenster konnte nicht geöffnet werden. {e}")
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        if env::current_exe()
            .ok()
            .is_some_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
        {
            rfd::MessageDialog::new()
                .set_title("Dispersion")
                .set_description(format!("{e:#}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        std::process::exit(1);
    }
}
