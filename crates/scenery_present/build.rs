//! Sets `cfg(gpu)` when any GPU backend is built, for the code they share:
//! the wgpu device, surface and pipeline cache.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(gpu)");
    let gpu = ["WGPU", "VELLO", "VELLO_GPU"].iter().any(|feature| {
        std::env::var_os(format!("CARGO_FEATURE_{feature}")).is_some()
    });
    if gpu {
        println!("cargo::rustc-cfg=gpu");
    }
}
