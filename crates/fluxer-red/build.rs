//! On Windows, looks for the Blood DLL when it is first used and not when the app starts. The
//! installer, and the copy of the app that uninstalls it, run without the DLL beside them.

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:fluxer_red_blood.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/fluxer-red.ico");
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/fluxer-red.ico");
        resource.set("ProductName", "fluxer-red");
        resource.set("FileDescription", "fluxer-red");
        resource.compile().expect("compile the icon of the app");
    }
}
