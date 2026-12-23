//! Gives `windup.exe` its icon, and the version that Windows shows in its properties.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "WindUp")
        .set("FileDescription", "WindUp")
        .compile()
}
