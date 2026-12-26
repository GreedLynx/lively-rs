use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/lively-rs.ico");
    println!("cargo:rerun-if-changed=assets/lively-rs.rc");
    println!("cargo:rerun-if-env-changed=WINDRES");
    let windres = env::var_os("WINDRES").map(PathBuf::from).or_else(|| {
        // Keep w64devkit's linker off PATH.
        env::var_os("LOCALAPPDATA")
            .map(|dir| PathBuf::from(dir).join(r"w64devkit-root\w64devkit\bin\windres.exe"))
            .filter(|path| path.is_file())
    }).unwrap_or_else(|| "windres".into());
    let icon = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("icon.o");
    let status = Command::new(windres)
        .args(["-i", "assets/lively-rs.rc", "-O", "coff", "-o"])
        .arg(&icon)
        .status()
        .expect("Set WINDRES to the path of windres.exe");
    assert!(status.success(), "Failed to compile the application icon");
    println!("cargo:rustc-link-arg={}", icon.display());
}
