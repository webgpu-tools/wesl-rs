fn main() {
    wesl::PackageBuilder::new("foo")
        .add_package(&bar::bar::PACKAGE)
        .scan_root("shaders")
        .expect("failed to scan WESL files")
        .build_artifact()
        .expect("failed to build artifact");
}