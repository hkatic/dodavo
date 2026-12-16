//! Says which user interface this library is for: a desktop's (the Mac's and
//! Linux's, with chats, sounds, updates and settings of their own) or
//! Android's. DODAVO_FLAVOR=mobile builds Android's on Linux, which is how
//! its tests run on a computer.

use std::env;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(desktop)");
    println!("cargo:rerun-if-env-changed=DODAVO_FLAVOR");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let mobile = os == "android" || env::var("DODAVO_FLAVOR").as_deref() == Ok("mobile");
    if !mobile && (os == "macos" || os == "linux") {
        println!("cargo:rustc-cfg=desktop");
    }
}
