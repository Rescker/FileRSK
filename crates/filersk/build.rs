//! Embute ícone e metadados de versão no recurso Windows de `filersk.exe`.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        res.set("ProductName", "FileRSK");
        res.set(
            "FileDescription",
            "FileRSK — Cliente FTP/FTPS leve para Windows",
        );
        if let Err(error) = res.compile() {
            println!("cargo:warning=falha ao embutir recurso Windows: {error}");
        }
    }
}
