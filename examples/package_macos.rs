//! Build the native Finder application and its portable, data-free archive.
//! Run with cargo run --release --locked --example package_macos.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

const ARCHIVE: &str = "Dispersion-SPX-macOS-arm64.zip";
const INFO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>de</string>
  <key>CFBundleDisplayName</key><string>Dispersion</string>
  <key>CFBundleName</key><string>Dispersion</string>
  <key>CFBundleExecutable</key><string>dispersion</string>
  <key>CFBundleIconFile</key><string>Dispersion.icns</string>
  <key>CFBundleIdentifier</key><string>local.dispersion.spx</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>@VERSION@</string>
  <key>CFBundleVersion</key><string>@VERSION@</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.finance</string>
</dict>
</plist>
"#;

fn run(c: &mut Command) -> Result<()> {
    let code = c.status().with_context(|| format!("{c:?}"))?;
    ensure!(code.success(), "Fehler bei {c:?}");
    Ok(())
}
fn sample(x: f32, y: f32) -> [f32; 4] {
    let u = (x - 0.5) / 0.42;
    let v = (y - 0.49) / 0.42;
    let r = u.powi(5).abs() + v.powi(5).abs();
    if r > 1. {
        let shadow = (1.12 - u.powi(4) - (v - 0.065).powi(4)).clamp(0., 0.19);
        return [0., 0., 0., shadow];
    }
    let mut color = if r > 0.958 {
        [53., 78., 89., 1.]
    } else {
        [
            13. + 8. * (1. - y),
            21. + 17. * (1. - y),
            31. + 18. * (1. - y),
            1.,
        ]
    };
    let glow = 1. - ((x - 0.48).hypot(y - 0.38) * 1.8).min(1.);
    color[1] += 11. * glow;
    color[2] += 7. * glow;
    let (a, b) = ((x - 0.19) * 36. / 0.62, (y - 0.18) * 36. / 0.62);
    let slant = a + (b - 5.) * 0.5714;
    if ((5.0..26.).contains(&b) && (13.0..21.).contains(&slant))
        || ((5.0..31.).contains(&b) && (26.0..34.).contains(&slant))
    {
        return [
            58. + 26. * (1. - y),
            230. - 16. * y,
            192. + 14. * (1. - y),
            1.,
        ];
    }
    if (19.0..31.).contains(&b)
        && a >= 31. - (b - 19.) * 7. / 12.
        && a <= 35. - (b - 26.).abs() * 0.58
    {
        return [148., 250., 224., 1.];
    }
    color
}
fn image(n: usize) -> Result<Vec<u8>> {
    let samples = if n <= 64 { 8 } else { 3 };
    let mut data = Vec::with_capacity(n * n * 4);
    for j in 0..n {
        for i in 0..n {
            let mut sum = [0.; 4];
            for v in 0..samples {
                for u in 0..samples {
                    let norm = |a: usize, b: usize| {
                        ((a * samples + b) as f32 + 0.5) / (samples * n) as f32
                    };
                    let p = sample(norm(i, u), norm(j, v));
                    for k in 0..3 {
                        sum[k] += p[k] * p[3];
                    }
                    sum[3] += p[3];
                }
            }
            for c in &sum[..3] {
                data.push((c / sum[3].max(0.0001)).round() as u8);
            }
            data.push((255. * sum[3] / (samples * samples) as f32).round() as u8);
        }
    }
    let mut bytes = Vec::new();
    {
        let mut png = png::Encoder::new(&mut bytes, n as u32, n as u32);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.write_header()?.write_image_data(&data)?;
    }
    Ok(bytes)
}
fn icon() -> Result<Vec<u8>> {
    let mut bytes = b"icns\0\0\0\0".to_vec();
    for (id, n) in [
        ("icp4", 16),
        ("icp5", 32),
        ("icp6", 64),
        ("ic07", 128),
        ("ic08", 256),
        ("ic09", 512),
        ("ic10", 1024),
        ("ic11", 32),
        ("ic12", 64),
        ("ic13", 256),
        ("ic14", 512),
    ] {
        let img = image(n)?;
        bytes.extend(id.as_bytes());
        bytes.extend(((img.len() + 8) as u32).to_be_bytes());
        bytes.extend(img);
    }
    let size = (bytes.len() as u32).to_be_bytes();
    bytes[4..8].copy_from_slice(&size);
    Ok(bytes)
}
fn main() -> Result<()> {
    ensure!(
        cfg!(all(target_os = "macos", target_arch = "aarch64")),
        "Apple Silicon erforderlich"
    );
    std::env::set_current_dir(env!("CARGO_MANIFEST_DIR"))?;
    run(Command::new("cargo").args([
        "build",
        "--bin",
        "dispersion",
        "--release",
        "--locked",
        "--offline",
    ]))?;
    let exe = Path::new("target/release/dispersion").canonicalize()?;
    run(Command::new("/usr/bin/lipo")
        .args(["-verify_arch", "arm64"])
        .arg(&exe))?;
    let id = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let dir = PathBuf::from(format!("target/bundle-{id}"));
    let stage = dir.join("Dispersion SPX");
    let app = stage.join("Dispersion.app");
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;
    fs::copy(&exe, contents.join("MacOS/dispersion"))?;
    fs::write(
        contents.join("Info.plist"),
        INFO.replace("@VERSION@", env!("CARGO_PKG_VERSION")),
    )?;
    fs::write(contents.join("Resources/Dispersion.icns"), icon()?)?;
    run(Command::new("/usr/bin/plutil")
        .arg("-lint")
        .arg(contents.join("Info.plist")))?;
    run(Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-", "--timestamp=none"])
        .arg(&app))?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(&app))?;
    for (from, to) in [
        ("docs/Start.txt", "Start.txt"),
        ("docs/Modell.md", "Modell.md"),
        ("docs/IB-Vergleich.md", "IB-Vergleich.md"),
        ("universe.txt", "Aktienliste.txt"),
    ] {
        fs::copy(from, stage.join(to))?;
    }
    run(Command::new("/usr/bin/zip").current_dir(&dir).args([
        "-X",
        "-q",
        "-r",
        ARCHIVE,
        "Dispersion SPX",
    ]))?;
    run(Command::new("/usr/bin/unzip")
        .current_dir(&dir)
        .args(["-tq", ARCHIVE]))?;
    let sum = Command::new("/usr/bin/shasum")
        .current_dir(&dir)
        .args(["-a", "256", ARCHIVE])
        .output()?;
    ensure!(sum.status.success(), "SHA-256 fehlgeschlagen");
    let sha = format!("{ARCHIVE}.sha256");
    fs::write(dir.join(&sha), sum.stdout)?;
    let dest = Path::new("release");
    fs::create_dir_all(dest)?;
    let bundle = dest.join("Dispersion.app");
    if bundle.exists() {
        ensure!(
            fs::read_to_string(bundle.join("Contents/Info.plist"))?
                .contains("local.dispersion.spx"),
            "Fremde App am Zielort"
        );
        fs::rename(&bundle, dir.join("previous.app"))?;
    }
    fs::rename(&app, &bundle)?;
    fs::rename(dir.join(ARCHIVE), dest.join(ARCHIVE))?;
    fs::rename(dir.join(&sha), dest.join(&sha))?;
    println!("{}", bundle.canonicalize()?.display());
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn mask_and_brand_colors() {
        assert_eq!(super::sample(0., 0.)[3], 0.);
        assert_eq!(super::sample(0.48, 0.30)[3], 1.);
        assert!(super::sample(0.48, 0.30)[1] > 190.);
    }
}
