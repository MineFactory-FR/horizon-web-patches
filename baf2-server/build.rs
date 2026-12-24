#[path = "../../packaging/executable_link.rs"]
mod executable_link;

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    for arg in executable_link::arguments(&target_os, &target_env) {
        println!("cargo:rustc-link-arg-bin=horizon-baf2-server={arg}");
    }
}
