//! Builds the Blood package `blood/core` into a static library and links it. Blood has none for
//! Windows, where it is a DLL that goes beside the app.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let package = root.join("blood/core");
    let version_file = root.join(".blood-version");
    println!("cargo:rerun-if-env-changed=BLOOD");
    println!("cargo:rerun-if-env-changed=BLOOD_CC");
    println!("cargo:rerun-if-env-changed=BLOOD_CPU");
    println!("cargo:rerun-if-changed={}", version_file.display());
    println!("cargo:rerun-if-changed={}", package.display());

    let blood = blood_path();
    let wanted = fs::read_to_string(&version_file).expect("read .blood-version");
    let wanted = wanted.trim();
    let output = Command::new(&blood)
        .arg("--version")
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "can't run {}: {e}. Install Blood {wanted} (see README.md)",
                blood.display()
            )
        });
    let found = String::from_utf8_lossy(&output.stdout);
    assert!(
        found.split_whitespace().nth(1) == Some(wanted),
        "fluxer-red needs Blood {wanted}, but {} is: {found}",
        blood.display()
    );

    let target = env::var("TARGET").unwrap();
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let windows = os == "windows";
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let (kind, library) = if windows {
        ("cdylib", out.join("fluxer_red_blood.dll"))
    } else {
        ("staticlib", out.join("libfluxer_red_blood.a"))
    };
    let mut build = Command::new(&blood);
    if env::var_os("BLOOD_CPU").is_none() && target.starts_with("x86_64") {
        // Blood asks for AVX2 if nothing is said, and the app has to run on older computers too.
        build.env("BLOOD_CPU", "generic");
    }
    let status = build
        .current_dir(&package)
        .args([
            "build",
            ".",
            "--release",
            "--emit",
            kind,
            "--target",
            &target,
        ])
        .arg("--db")
        .arg(out.join("store"))
        .arg("-o")
        .arg(&library)
        .status()
        .expect("run blood build");
    assert!(status.success(), "blood build failed for {target}");

    // On Windows it is how `cargo run` and `cargo test` find the DLL.
    println!("cargo:rustc-link-search=native={}", out.display());
    if windows {
        // OUT_DIR is `<profile>/build/<package>/out`. The packages take the DLL from beside the app.
        let profile = out.ancestors().nth(3).expect("the folder of the profile");
        fs::copy(&library, profile.join("fluxer_red_blood.dll")).expect("copy the DLL");
        return;
    }
    println!("cargo:rustc-link-lib=static=fluxer_red_blood");
    if os == "linux" {
        println!("cargo:rustc-link-lib=m");
    }
}

fn blood_path() -> PathBuf {
    if let Some(path) = env::var_os("BLOOD") {
        let path = PathBuf::from(path);
        // A bare name is looked up in PATH. A relative path has to survive the change of folder.
        return if path.components().count() > 1 {
            std::path::absolute(path).expect("resolve BLOOD")
        } else {
            path
        };
    }
    let installed = env::home_dir().map(|home| home.join(".blood/bin/blood"));
    installed
        .filter(|path| path.exists())
        .unwrap_or_else(|| "blood".into())
}
