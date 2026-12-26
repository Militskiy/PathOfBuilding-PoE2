//! Build the same original faceted jewel for the window and Windows Explorer.
use std::{env, fs, path::PathBuf, process::Command};

fn jewel(x: f32, y: f32) -> [u8; 4] {
    let (a, b) = (x.abs(), y.abs());
    let diamond = a * 1.78 + b;
    let ring = (a * a + b * b).sqrt();
    if diamond < 0.7 {
        return match (x < 0., y < 0.) {
            (true, true) => [255, 195, 102, 255],
            (false, true) => [247, 107, 38, 255],
            (true, false) => [215, 58, 27, 255],
            (false, false) => [143, 29, 18, 255],
        };
    }
    if (0.78..0.94).contains(&diamond)
        || (0.66..0.73).contains(&ring)
        || (a > 0.34 && a < 0.91 && ((b * 0.52 + a) - 0.88).abs() < 0.035 && y < 0.)
    {
        return [225, 178, 101, 255];
    }
    if ring > 0.82 && diamond > 1.02 {
        return [0; 4];
    }
    [20, 21, 23, 255]
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    const N: u32 = 64;
    let pixels: Vec<u8> = (0..N * N)
        .flat_map(|i| {
            jewel(
                (i % N) as f32 / 32. - 0.984375,
                (i / N) as f32 / 32. - 0.984375,
            )
        })
        .collect();
    fs::write(out.join("crest.rgba"), &pixels).unwrap();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mask = N * N / 8;
    let mut icon = vec![0, 0, 1, 0, 1, 0, N as u8, N as u8, 0, 0, 1, 0, 32, 0];
    for word in [
        40 + 4 * N * N + mask,
        22,
        40,
        N,
        2 * N,
        1 + (32 << 16),
        0,
        4 * N * N,
        0,
        0,
        0,
        0,
    ] {
        icon.extend(word.to_le_bytes());
    }
    for line in pixels.as_chunks::<{ (4 * N) as usize }>().0.iter().rev() {
        for c in line.as_chunks::<4>().0 {
            icon.extend([c[2], c[1], c[0], c[3]]);
        }
    }
    icon.resize(icon.len() + mask as usize, 0);
    fs::write(out.join("crest.ico"), icon).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let numbers = version.replace('.', ",");
    let resources = format!(
        r#"1 ICON "crest.ico"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "PoE2 Optimizer\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "InternalName", "poe2-optimizer\0"
            VALUE "OriginalFilename", "poe2-optimizer.exe\0"
            VALUE "ProductName", "PoE2 Optimizer\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );
    fs::write(out.join("crest.rc"), resources).unwrap();
    let (tool, args, target) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        (
            "windres",
            vec!["crest.rc", "-O", "coff", "-o", "crest.o"],
            "crest.o",
        )
    } else {
        (
            "rc.exe",
            vec!["/nologo", "/focrest.res", "crest.rc"],
            "crest.res",
        )
    };
    if Command::new(tool)
        .current_dir(&out)
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
    {
        println!(
            "cargo:rustc-link-arg-bin=poe2-optimizer={}",
            out.join(target).display()
        );
    } else {
        println!("cargo:warning=Windows resources unavailable. Using the window icon only.");
    }
}
