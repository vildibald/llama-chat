//! The commands that the page may call, see `src/commands.rs`. Nothing is allowed that is not granted.

fn main() {
    let commands = tauri_build::AppManifest::new().commands(&[
        // Of the page in `ui`.
        "server",
        "choose_server",
        // Of the page of llama-chat.
        "state",
        "pair",
        "add_server",
        "remove_server",
        "set_disabled",
        "login",
        "change_server",
        "close_window",
        "set_control",
        "show_window",
        // Of the button on the screen.
        "stop_control",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(commands);
    tauri_build::try_build(attributes).expect("building the app");
}
