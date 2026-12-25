//! Regression test for https://github.com/webgpu-tools/wesl-rs/issues/373

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

#[test]
fn package_module_matching_dependency_crate_compiles() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/package_dep_shadow/foo/Cargo.toml");

    let mut cmd = Command::new("cargo");
    cmd.arg("check")
        .arg("--manifest-path")
        .arg(&manifest)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Ok(toolchain) = std::env::var("RUSTUP_TOOLCHAIN") {
        cmd.env("RUSTUP_TOOLCHAIN", toolchain);
    } else {
        cmd.env("RUSTUP_TOOLCHAIN", "1.99.1");
    }

    let output = cmd.output().expect("failed to run cargo check on fixture");
    assert!(
        output.status.success(),
        "expected fixture package to compile:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
