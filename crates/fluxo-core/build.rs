//! Builds the Blood package `blood/core` into a static library and links it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let package = root.join("blood/core");
    let version_file = root.join(".blood-version");
    println!("cargo:rerun-if-env-changed=BLOOD");
    println!("cargo:rerun-if-env-changed=BLOOD_CC");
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
        "fluxo needs Blood {wanted}, but {} is: {found}",
        blood.display()
    );

    let target = env::var("TARGET").unwrap();
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let status = Command::new(&blood)
        .current_dir(&package)
        .args([
            "build",
            ".",
            "--release",
            "--emit",
            "staticlib",
            "--target",
            &target,
        ])
        .arg("--db")
        .arg(out.join("store"))
        .arg("-o")
        .arg(out.join("libfluxo_blood.a"))
        .status()
        .expect("run blood build");
    assert!(status.success(), "blood build failed for {target}");

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=fluxo_blood");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "linux" {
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
