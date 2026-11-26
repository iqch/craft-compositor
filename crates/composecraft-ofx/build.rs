fn main() {
    cc::Build::new()
        .include("native/include")
        .include("native")
        .file("native/properties.c")
        .file("native/parameters.c")
        .file("native/suites.c")
        .file("native/host.c")
        .file("native/fixture.c")
        .flag_if_supported("-std=c11")
        .warnings(true)
        .compile("composecraft_ofx_host");
    if cfg!(unix) { println!("cargo:rustc-link-lib=pthread"); }
    println!("cargo:rerun-if-changed=native");
}
