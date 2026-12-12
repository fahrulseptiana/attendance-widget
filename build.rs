//! Build step: embeds the widget's Feather clock as the executable's icon.
//!
//! The icon is generated from `src/icons` instead of being a committed image, so
//! the exe, the window and the tray all show the same artwork from one source.
//! Windows needs it as a resource, which is compiled here with the SDK's
//! `rc.exe`; when that cannot be found the build still succeeds, only without an
//! icon.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "src/icons/mod.rs"]
mod icons;

mod product {
    include!("src/product.rs");
}

use icons::{BRAND_COLOUR, Icon};

/// Sizes Windows asks for: menu, taskbar, large icons, and the 256px shell view.
const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icons");
    println!("cargo:rerun-if-changed=src/product.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let ico = out_dir.join("attendance-widget.ico");

    if let Err(err) = write_ico(&ico) {
        println!("cargo:warning=could not generate the app icon: {err}");
        return;
    }

    let rc = out_dir.join("attendance-widget.rc");
    let res = out_dir.join("attendance-widget.res");
    let escaped = ico.display().to_string().replace('\\', "\\\\");

    if let Err(err) = fs::write(&rc, resource_script(&escaped)) {
        println!("cargo:warning=could not write the resource script: {err}");
        return;
    }

    let Some(rc_exe) = find_rc() else {
        println!("cargo:warning=Windows SDK rc.exe not found; building without an app icon");
        return;
    };

    let compiled = Command::new(&rc_exe)
        .arg("/nologo")
        // The script is UTF-8, so rc must not fall back to the ANSI codepage
        // (the copyright line uses "©").
        .arg("/c")
        .arg("65001")
        .arg("/fo")
        .arg(&res)
        .arg(&rc)
        .status();

    match compiled {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", res.display());
        }
        other => println!("cargo:warning=rc.exe failed ({other:?}); building without an app icon"),
    }
}

/// Icon plus version metadata, as an `rc.exe` script.
fn resource_script(icon_path: &str) -> String {
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let [major, minor, patch, build] = version_parts(&version);
    let name = product::NAME;

    format!(
        r#"1 ICON "{icon_path}"

1 VERSIONINFO
 FILEVERSION {major},{minor},{patch},{build}
 PRODUCTVERSION {major},{minor},{patch},{build}
 FILEFLAGSMASK 0x3fL
 FILEFLAGS 0x0L
 FILEOS 0x40004L
 FILETYPE 0x1L
 FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "{name}"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "attendance-widget"
            VALUE "LegalCopyright", "© Fahrul Septiana"
            VALUE "OriginalFilename", "attendance-widget.exe"
            VALUE "ProductName", "{name}"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    )
}

/// `1.2.3` → `[1, 2, 3, 0]`; pre-release/build suffixes are ignored.
fn version_parts(version: &str) -> [u16; 4] {
    let numeric = version.split(['-', '+']).next().unwrap_or(version);

    let mut parts = [0u16; 4];
    for (slot, text) in parts.iter_mut().zip(numeric.split('.')) {
        if let Ok(value) = text.parse() {
            *slot = value;
        }
    }
    parts
}

/// Writes a multi-size 32-bit ICO, one DIB per size.
fn write_ico(path: &Path) -> std::io::Result<()> {
    let images: Vec<(u32, Vec<u8>)> = SIZES
        .iter()
        .map(|&size| {
            let pixels = icons::rasterize(Icon::Clock, size, BRAND_COLOUR);
            (size, dib(size, &pixels))
        })
        .collect();

    let mut file = Vec::new();

    // ICONDIR
    file.extend_from_slice(&0u16.to_le_bytes()); // reserved
    file.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    file.extend_from_slice(&(images.len() as u16).to_le_bytes());

    let mut offset = 6 + 16 * images.len() as u32;
    for (size, bytes) in &images {
        // 256 is encoded as 0 in the directory.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        file.push(side); // width
        file.push(side); // height
        file.push(0); // palette colours
        file.push(0); // reserved
        file.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        file.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        file.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        file.extend_from_slice(&offset.to_le_bytes());
        offset += bytes.len() as u32;
    }

    for (_, bytes) in &images {
        file.extend_from_slice(bytes);
    }

    fs::write(path, file)
}

/// One icon image: a 32-bit DIB (BGRA, bottom-up) plus its transparency mask.
fn dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let pixels = (size * size * 4) as usize;
    let mask_row = size.div_ceil(32) as usize * 4;
    let mask = mask_row * size as usize;

    let mut out = Vec::with_capacity(40 + pixels + mask);

    // BITMAPINFOHEADER. The height covers the colour image and the mask.
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(pixels as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]); // pixels per metre, palette counts

    // Colour data, bottom-up, BGRA.
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }

    // Transparency mask. The alpha channel above already carries transparency.
    out.resize(out.len() + mask, 0);
    out
}

/// Newest `rc.exe` from the installed Windows SDK, matching the target CPU.
fn find_rc() -> Option<PathBuf> {
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };

    let program_files = std::env::var("ProgramFiles(x86)")
        .or_else(|_| std::env::var("ProgramFiles"))
        .ok()?;
    let bin = Path::new(&program_files)
        .join("Windows Kits")
        .join("10")
        .join("bin");

    let mut versions: Vec<PathBuf> = fs::read_dir(bin)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    // Version directories sort lexicographically for the SDK's naming scheme.
    versions.sort();
    versions.reverse();

    versions
        .into_iter()
        .map(|version| version.join(arch).join("rc.exe"))
        .find(|candidate| candidate.is_file())
}
