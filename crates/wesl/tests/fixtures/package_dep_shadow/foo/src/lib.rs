wesl_core::wesl_pkg!(pub foo);

/// Force linkage of the generated package (including external `bar` dependency refs).
pub fn package() -> &'static wesl_core::StaticPackage {
    &foo::PACKAGE
}