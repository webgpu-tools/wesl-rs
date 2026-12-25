//! Shader packaging.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use crate::{
    error::{Diagnostic, Error, TomlError},
    pass,
    toml_cfg::{self, WeslToml},
};
use wgsl_parse::{
    lexer::{Lexer, Token},
    syntax::{ModulePath, TranslationUnit},
};
use wgsl_types::idents::RESERVED_WORDS;

pub use wesl_core::{StaticPackage, StaticPackageModule};

#[cfg(feature = "package")]
use quote::{format_ident, quote};

/// WGSL identifier predicate, including reserved words, but excluding keywords.
pub(crate) fn is_mod_ident(name: &str) -> bool {
    let mut lex = Lexer::new(name);
    RESERVED_WORDS.contains(&name)
        || matches!(
            (lex.next(), lex.next()),
            (Some(Ok((_, Token::Ident(_), _))), None)
        )
}

// https://github.com/webgpu-tools/wesl-spec/blob/main/Imports.md#reference-level-explanation
pub(crate) const RESERVED_MOD_NAMES: &[&str] = &[
    // WGSL keywords
    "const_assert",
    "continue",
    "continuing",
    "default",
    "diagnostic",
    "discard",
    "else",
    "enable",
    "false",
    "fn",
    "for",
    "if",
    "let",
    "loop",
    "override",
    "requires",
    "return",
    "struct",
    "switch",
    "true",
    "var",
    "while",
    // WESL keywords
    "self",
    "super",
    "package",
    "as",
    "import",
];

/// A builder that generates code for WESL packages.
///
/// WESL packages are bundles of shader files that can be reused in other projects, like
/// Rust crates. See the `consumer` example to see how to use them.
///
/// This type is mainly designed to be used in a build script (`build.rs` file). Add `wesl`
/// to the build-dependencies of your project and enable the `package` feature flag.
///
/// # Usage
///
/// ```no_run
/// // in build.rs
/// # #[allow(clippy::needless_doctest_main)]
/// fn main() {
/// #  #[cfg(feature = "package")]
///    wesl::package::PackageBuilder::new("my_package")
///        // read all wesl files in the directory "src/shaders"
///        .scan_root("src/shaders")
///        .expect("failed to scan WESL files")
///        // validation is optional
///        .validate()
///        .inspect_err(|e| eprintln!("{e}"))
///        .expect("validation error")
///        // write "my_package.rs" in OUT_DIR
///        .build_artifact()
///        .expect("failed to build artifact");
/// }
/// ```
///
/// Then, in your `lib.rs` file, expose the generated module with the [`wesl_core::wesl_pkg`] macro.
///
/// ```rust,ignore
/// wesl::wesl_pkg!(pub my_package);
/// ```
///
/// The package name must be a valid rust identifier, E.g. it must not contain dashes `-`.
/// Dashes are replaced with underscores `_`.
pub struct PackageBuilder {
    name: String,
    dependencies: Vec<&'static StaticPackage>,
}

/// The type holding the source code of packages.
///
/// This struct is produced by [`PackageBuilder::scan_root`], but one can also create or edit
/// packages manually by modifying this struct. The final package is produced by calling
/// [`Self::build_artifact`] or [`Self::codegen`].
pub struct Package {
    pub crate_name: String,
    pub root: PackageModule,
    pub dependencies: Vec<&'static StaticPackage>,
}

/// The type holding the source code of individual modules in packages.
///
/// See [`Package`].
#[derive(Debug)]
pub struct PackageModule {
    pub name: String,
    pub source: String,
    pub submodules: Vec<PackageModule>,
}

/// Error type for [`PackageBuilder::scan_root`].
#[derive(Debug, thiserror::Error)]
pub enum ScanDirectoryError {
    #[error("Package root directory not found: `{0}`")]
    RootNotFound(PathBuf),
    #[error("Module name `{0}` is reserved")]
    ReservedModName(String),
    #[error("I/O error while scanning package directory: {0}")]
    Io(#[from] std::io::Error),
}

fn cargo_crate_name() -> String {
    std::env::var("CARGO_PKG_NAME").expect("CARGO_PKG_NAME environment variable is not defined")
}

impl PackageBuilder {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.replace('-', "_"),
            dependencies: Vec::new(),
        }
    }

    /// Add a package dependency.
    ///
    /// Learn more about packages in [`PackageBuilder`].
    pub fn add_package(mut self, pkg: &'static StaticPackage) -> Self {
        self.dependencies.push(pkg);
        self
    }

    /// Add several package dependencies.
    ///
    /// Learn more about packages in [`PackageBuilder`].
    pub fn add_packages(mut self, pkgs: impl IntoIterator<Item = &'static StaticPackage>) -> Self {
        for pkg in pkgs {
            self = self.add_package(pkg);
        }
        self
    }

    // TODO: semantics have changed: the package root module is now in a special `package.wesl` file relative to the root dir.
    /// Read all files to include in the package, starting from the package root directory.
    ///
    /// The package will include all `.wesl` and `.wgsl` files reachable from the package root, recursively.
    pub fn scan_root(self, pkg_root_dir: impl AsRef<Path>) -> Result<Package, ScanDirectoryError> {
        fn process_path(path: &Path) -> Result<Option<PackageModule>, ScanDirectoryError> {
            let path_with_ext_wesl = path.with_extension("wesl");
            let path_with_ext_wgsl = path.with_extension("wgsl");
            let path_without_ext = path.with_extension("");
            let path_filename = path_without_ext
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .to_string();

            if !path_with_ext_wesl.is_file()
                && !path_with_ext_wgsl.is_file()
                && !path_without_ext.is_dir()
            {
                return Ok(None);
            }

            if RESERVED_MOD_NAMES.contains(&path_filename.as_str()) {
                return Err(ScanDirectoryError::ReservedModName(path_filename));
            }

            if !is_mod_ident(&path_filename) {
                // skip file or directory names that are not valid identifiers,
                // but WGSL reserved words not in RESERVED_MOD_NAMES are allowed.
                println!(
                    "cargo::warning=skipped file/dir: not a WGSL ident `{path_filename}` {path:?}"
                );
                return Ok(None);
            }

            // check for source file
            let source = if path_with_ext_wesl.is_file() {
                std::fs::read_to_string(&path_with_ext_wesl)?
            } else if path_with_ext_wgsl.is_file() {
                std::fs::read_to_string(&path_with_ext_wgsl)?
            } else {
                String::new()
            };

            // check for submodules
            let mut submodules = Vec::new();
            if path_without_ext.is_dir() {
                // use a sorted set to avoid duplicate entries and to keep the scan order deterministic
                let mut unique_submodules = BTreeSet::new();
                for entry in std::fs::read_dir(&path_without_ext)? {
                    let Ok(entry) = entry else { continue };
                    let submodule_path = entry.path().with_extension("");
                    unique_submodules.insert(submodule_path);
                }
                for entry in unique_submodules {
                    // errors in the top module should be returned
                    // other errors should only be logged
                    match process_path(&entry) {
                        Ok(Some(module)) => submodules.push(module),
                        Ok(None) => {}
                        Err(err) => {
                            println!("cargo::error=error processing submodule {entry:?}: {err}")
                        }
                    }
                }
            };

            // check for empty module
            if source.is_empty() && submodules.is_empty() {
                return Ok(None);
            }

            let module = PackageModule {
                name: path_filename,
                source,
                submodules,
            };

            Ok(Some(module))
        }

        let pkg_root_dir = pkg_root_dir.as_ref().to_path_buf();
        let potential_module = process_path(&pkg_root_dir)?;
        let Some(mut module) = potential_module else {
            return Err(ScanDirectoryError::RootNotFound(pkg_root_dir));
        };
        // top level module should be named by package builder and not file path
        module.name = self.name;

        Ok(Package {
            crate_name: cargo_crate_name(),
            root: module,
            dependencies: self.dependencies,
        })
    }

    // TODO: semantics have changed: the package root module is now in a special `package.wesl` file relative to the root dir.
    /// Reads a wesl.toml file and builds a package from its configuration.
    ///
    /// The wesl.toml file should be located in the given directory and contain:
    /// - `edition` (required), `root`, `include`, `exclude` as top-level keys
    /// - `[dependencies]` section (optional)
    ///
    /// # Example
    ///
    /// ```no_run
    /// # #[cfg(feature = "package")]
    /// wesl::package::PackageBuilder::new("my_package")
    ///     .scan_toml(".")  // looks for ./wesl.toml
    ///     .expect("failed to scan WESL files")
    ///     .build_artifact()
    ///     .expect("failed to build artifact");
    /// ```
    pub fn scan_toml(self, toml_path: impl AsRef<Path>) -> Result<Package, TomlError> {
        let mut toml_path = toml_path.as_ref().to_path_buf();

        if toml_path.is_dir() {
            toml_path.push("wesl.toml");
        }

        if !toml_path.is_file() {
            return Err(TomlError::TomlNotFound(toml_path));
        }

        let dir = toml_path.parent().unwrap(/* SAFETY: toml_path is a file, must have a parent. */);

        let config = WeslToml::from_file(&toml_path)?;
        let result = toml_cfg::scan_from_config(&self.name, dir, &config)?;

        for warning in &result.warnings {
            println!("cargo::warning={warning}");
        }

        Ok(Package {
            crate_name: cargo_crate_name(),
            root: result.module,
            dependencies: self.dependencies,
        })
    }
}

impl PackageModule {
    fn validate(&self, parent_path: ModulePath) -> Result<(), Error> {
        let mut path = parent_path.clone();
        path.push(&self.name);

        eprintln!("INFO: validate {path}");

        let to_diagnostic = |e: Error| {
            Diagnostic::from(e)
                .with_module_path(path.clone(), None)
                .with_source(self.source.clone())
        };
        let mut module: TranslationUnit = self
            .source
            .parse()
            .map_err(|e: wgsl_parse::Error| to_diagnostic(e.into()))?;
        pass::retarget_idents(&mut module);
        pass::validate_wesl(&module).map_err(|e| to_diagnostic(e.into()))?;
        for module in &self.submodules {
            module.validate(path.clone())?;
        }
        Ok(())
    }
}

impl Package {
    /// Run [validation][pass::validate_wesl] on each of the scanned files.
    pub fn validate(self) -> Result<Self, Error> {
        self.root.validate(ModulePath::new_root())?;
        Ok(self)
    }
}

#[cfg(feature = "package")]
impl PackageModule {
    fn codegen(&self) -> proc_macro2::TokenStream {
        let mod_ident = format_ident!("r#{}", self.name);
        let name = &self.name;
        let source = &self.source;

        let submodules = self.submodules.iter().map(|submod| {
            let name = &submod.name;
            let ident = format_ident!("r#{}", name);
            quote! { &#ident::MODULE }
        });

        let submods = self.submodules.iter().map(|submod| submod.codegen());

        quote! {
            pub mod #mod_ident {
                use super::StaticPackageModule;
                pub static MODULE: StaticPackageModule = StaticPackageModule {
                    name: #name,
                    source: #source,
                    submodules: &[#(#submodules),*]
                };

                #(#submods)*
            }
        }
    }
}

#[cfg(feature = "package")]
impl Package {
    /// Generate the rust code that holds the packaged wesl files.
    /// You probably want to use [`Self::build_artifact`] instead.
    pub fn codegen(&self) -> String {
        let deps = self.dependencies.iter().map(|dep| {
            let crate_name = format_ident!("r#{}", dep.crate_name);
            let mod_name = format_ident!("r#{}", dep.root.name);
            quote! { &::#crate_name::#mod_name::PACKAGE }
        });

        let crate_name = &self.crate_name;
        let root_name = &self.root.name;
        let root_source = &self.root.source;

        let submodules = self.root.submodules.iter().map(|submod| {
            let name = &submod.name;
            let ident = format_ident!("r#{}", name);
            quote! { &#ident::MODULE }
        });

        let submods = self.root.submodules.iter().map(|submod| submod.codegen());

        let tokens = quote! {
            pub static PACKAGE: StaticPackage = StaticPackage {
                crate_name: #crate_name,
                root: &MODULE,
                dependencies: &[#(#deps),*],
            };

            pub static MODULE: StaticPackageModule = StaticPackageModule {
                name: #root_name,
                source: #root_source,
                submodules: &[#(#submodules),*]
            };

            #(#submods)*
        };

        tokens.to_string()
    }

    /// Generate the build artifact that can then be exposed by the [`wesl_core::wesl_pkg`] macro.
    ///
    /// This function must be called from a `build.rs` file. Refer to the crate documentation
    /// for more details.
    ///
    /// # Panics
    /// Panics if the OUT_DIR environment variable is not set. This should not happen if
    /// ran from a `build.rs` file.
    pub fn build_artifact(&self) -> std::io::Result<()> {
        let code = self.codegen();
        let out_dir = std::path::Path::new(
            &std::env::var_os("OUT_DIR").expect("OUT_DIR environment variable is not defined"),
        )
        .join(format!("{}.rs", self.root.name));
        std::fs::write(&out_dir, code)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_root_is_deterministic() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/package_scan");

        let pkg = PackageBuilder::new("scan_test").scan_root(&dir).unwrap();
        let pkg_again = PackageBuilder::new("scan_test").scan_root(&dir).unwrap();

        let names = |module: &PackageModule| -> Vec<String> {
            module.submodules.iter().map(|m| m.name.clone()).collect()
        };

        assert_eq!(names(&pkg.root), ["alpha", "middle", "zeta"]);
        assert_eq!(names(&pkg.root.submodules[1]), ["beta"]);
        assert_eq!(names(&pkg.root), names(&pkg_again.root));
    }

    #[cfg(feature = "package")]
    #[test]
    fn codegen_uses_absolute_paths_for_dependencies() {
        static FAKE_BAR_MODULE: StaticPackageModule = StaticPackageModule {
            name: "bar",
            source: "",
            submodules: &[],
        };
        static FAKE_BAR: StaticPackage = StaticPackage {
            crate_name: "bar",
            root: &FAKE_BAR_MODULE,
            dependencies: &[],
        };

        let pkg = Package {
            crate_name: "foo".to_owned(),
            root: PackageModule {
                name: "foo".to_owned(),
                source: String::new(),
                submodules: vec![PackageModule {
                    name: "bar".to_owned(),
                    source: String::new(),
                    submodules: vec![],
                }],
            },
            dependencies: vec![&FAKE_BAR],
        };

        let code = pkg.codegen();
        let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            compact.contains("&::r#bar::r#bar::PACKAGE"),
            "dependency paths must be crate-absolute so local modules cannot shadow them:\n{code}"
        );
    }
}
