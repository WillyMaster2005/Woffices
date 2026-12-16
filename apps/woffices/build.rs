fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=../../assets/logo-woffices.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/logo-woffices.ico");
    res.set("ProductName", "Woffices Docs");
    res.set("FileDescription", "Woffices Docs");
    if let Err(err) = res.compile() {
        println!("cargo:warning=No se pudo incrustar el icono del ejecutable: {err}");
    }
}
