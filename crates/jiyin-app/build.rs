//! The app's icon, in the executable: the taskbar, the window and the tray
//! all take it from there.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ico/icon.ico")
        .canonicalize()
        .expect("the app's icon");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(icon.to_str().expect("the icon's path"));
    resource
        .compile()
        .expect("the icon could not be put in the executable");
}
