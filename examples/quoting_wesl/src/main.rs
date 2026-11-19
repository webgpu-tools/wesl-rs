use wesl_quote::quote_module;
use wgsl_parse::syntax::Ident;

fn main() {
    let ty = Ident::new("u32".to_string());
    let wgsl = quote_module! {
        struct S { field: #ty }
    };

    println!("{wgsl}");
}
