#[cfg(target_os = "macos")]
mod app;
#[cfg(any(target_os = "macos", test))]
mod menu;

#[cfg(target_os = "macos")]
fn main() -> Result<(), String> {
    objc2::rc::autoreleasepool(|_| app::run())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Sonoxide menu bar requires macOS");
    std::process::exit(1);
}
