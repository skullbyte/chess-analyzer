// The desktop app (`--features desktop`) needs Tauri's build step; the normal
// build doesn't.
fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::build();
}
