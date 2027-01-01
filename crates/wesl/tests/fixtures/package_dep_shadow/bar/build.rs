fn main() {
    wesl::PackageBuilder::new("bar")
        .scan_root("src/main")
        .expect("failed to scan WESL files")
        .build_artifact()
        .expect("failed to build artifact");
}