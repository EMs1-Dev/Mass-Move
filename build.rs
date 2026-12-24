//! On Windows, puts the app icon (assets/icon.ico) into the .exe so that
//! Explorer, the taskbar and shortcuts show it. Other systems need nothing here.

use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets").join("icon.ico");
    let rc = out.join("icon.rc");
    let ico_path = ico.to_string_lossy().replace('\\', "/");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let nums = version.replace('.', ",") + ",0";
    std::fs::write(
        &rc,
        format!(
            "1 ICON \"{ico_path}\"\n\
             1 VERSIONINFO\nFILEVERSION {nums}\nPRODUCTVERSION {nums}\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"040904B0\"\n  BEGIN\n   \
             VALUE \"FileDescription\", \"Mass Move\"\n   VALUE \"ProductName\", \"Mass Move\"\n   \
             VALUE \"FileVersion\", \"{version}\"\n   VALUE \"ProductVersion\", \"{version}\"\n  END\n END\n \
             BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x409, 1200\n END\nEND\n"
        ),
    )
    .unwrap();

    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let (tool, object) = if msvc { ("rc", out.join("icon.res")) } else { (windres(), out.join("icon.o")) };
    let status = if msvc {
        Command::new(tool).arg("/nologo").arg("/fo").arg(&object).arg(&rc).status()
    } else {
        Command::new(tool).arg("-O").arg("coff").arg("-i").arg(&rc).arg("-o").arg(&object).status()
    };
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", object.display()),
        _ => println!("cargo:warning=Could not run {tool}: the .exe is built without its icon"),
    }
}

fn windres() -> &'static str {
    if cfg!(windows) { "windres" } else { "x86_64-w64-mingw32-windres" }
}
