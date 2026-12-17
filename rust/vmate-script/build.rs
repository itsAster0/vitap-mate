// Keep in sync with the target dependency in Cargo.toml. Cargo doesn't
// expose a dependency's enabled features to our Rust source.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(luau_jit)");
    if matches!(
        std::env::var("CARGO_CFG_TARGET_ARCH").as_deref(),
        Ok("aarch64" | "x86_64")
    ) && std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("ios")
    {
        println!("cargo::rustc-cfg=luau_jit");
    }
}
