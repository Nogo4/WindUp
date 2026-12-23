//! Gives `windup-editor.exe` its icon, and the version that Windows shows in its properties. The
//! installer takes its own version from there.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("../assets/icon.ico")
        .set("ProductName", "WindUp")
        .set("FileDescription", "WindUp Editor")
        .compile()
}
