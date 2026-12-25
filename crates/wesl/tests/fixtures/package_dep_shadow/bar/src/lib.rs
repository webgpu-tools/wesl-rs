wesl_core::wesl_pkg!(pub bar);

/// Force linkage of the generated package (including dependency static refs).
pub fn package() -> &'static wesl_core::StaticPackage {
    &bar::PACKAGE
}