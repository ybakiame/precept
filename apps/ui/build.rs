//! Embeds the app icon (`assets/precept.ico`) in `precept-desktop.exe` on
//! Windows MSVC builds, as icon group 1: the one the window class, Explorer
//! and the taskbar show. Nothing happens for other targets.
#[path = "icon_res.rs"]
mod icon_res;

fn main() {
    println!("cargo::rerun-if-changed=assets/precept.ico");
    println!("cargo::rerun-if-changed=icon_res.rs");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !(windows && msvc) {
        return;
    }
    let ico = std::fs::read("assets/precept.ico").expect("read assets/precept.ico");
    let res = icon_res::res_from_ico(&ico).expect("assets/precept.ico is an icon file");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let path = out.join("precept-icon.res");
    std::fs::write(&path, res).expect("write the icon resource");
    println!(
        "cargo::rustc-link-arg-bin=precept-desktop={}",
        path.display()
    );
}
