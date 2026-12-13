//! Turns Rustcord's icon into a Windows resource and links it, so the
//! installer's file and window show the RC logo, and embeds the Rustcord
//! build it installs: the CLI, the loader and the launcher shim, taken from
//! the same `target` folder. Build those first (`scripts\make-release.ps1`
//! does); without them the installer is built empty and says so.

use std::path::PathBuf;

const PAYLOAD: [&str; 3] = ["rustcord.exe", "rustcord_loader.dll", "rustcord_shim.exe"];

fn main() {
    payload();
    let ico = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons/rustcord.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let data = std::fs::read(&ico).expect("assets/icons/rustcord.ico");
    let res = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("icon.res");
    std::fs::write(&res, resource(&data)).expect("write icon.res");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}

/// Writes `payload.rs`: the files the installer puts in place, or none.
fn payload() {
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    // OUT_DIR is inside target\<profile>\build\.
    let profile = out
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(|b| b.parent())
        .map(PathBuf::from)
        .unwrap_or_default();
    let files: Vec<PathBuf> = PAYLOAD.iter().map(|f| profile.join(f)).collect();
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    let code = if files.iter().all(|f| f.is_file()) {
        let entries: Vec<String> = PAYLOAD
            .iter()
            .zip(&files)
            .map(|(name, path)| {
                format!(
                    "    ({name:?}, include_bytes!({:?})),",
                    path.display().to_string()
                )
            })
            .collect();
        format!(
            "pub const FILES: &[(&str, &[u8])] = &[\n{}\n];\n",
            entries.join("\n")
        )
    } else {
        println!(
            "cargo:warning=Rustcord's files aren't built yet; this installer will be empty. Use scripts\\make-release.ps1."
        );
        "pub const FILES: &[(&str, &[u8])] = &[];\n".to_string()
    };
    std::fs::write(out.join("payload.rs"), code).expect("write payload.rs");
}

/// A `.res` file holding the `.ico`'s images as `RT_ICON`s and their
/// directory as `RT_GROUP_ICON` 1.
fn resource(ico: &[u8]) -> Vec<u8> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    let u16_at = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]);
    let count = u16_at(4);
    let mut out = Vec::new();
    // The empty resource every `.res` file starts with.
    entry(&mut out, 0, 0, &[], 0);
    let mut group = vec![0, 0, 1, 0];
    group.extend(count.to_le_bytes());
    for i in 0..count as usize {
        let at = 6 + i * 16;
        let (size, offset) = (u32_at(at + 8) as usize, u32_at(at + 12) as usize);
        entry(
            &mut out,
            RT_ICON,
            i as u16 + 1,
            &ico[offset..offset + size],
            0x1010,
        );
        // GRPICONDIRENTRY: the ICONDIRENTRY's first 12 bytes, then the id.
        group.extend(&ico[at..at + 12]);
        group.extend((i as u16 + 1).to_le_bytes());
    }
    entry(&mut out, RT_GROUP_ICON, 1, &group, 0x1030);
    out
}

fn entry(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8], flags: u16) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    out.extend([0xFF, 0xFF]);
    out.extend(kind.to_le_bytes());
    out.extend([0xFF, 0xFF]);
    out.extend(name.to_le_bytes());
    out.extend(0u32.to_le_bytes()); // data version
    out.extend(flags.to_le_bytes());
    out.extend(0x0409u16.to_le_bytes()); // language: English (US)
    out.extend(0u32.to_le_bytes()); // version
    out.extend(0u32.to_le_bytes()); // characteristics
    out.extend(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}
