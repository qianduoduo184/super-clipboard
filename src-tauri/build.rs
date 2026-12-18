fn main() {
    mod ipc_permissions { include!("src/ipc_commands.rs"); }
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(ipc_permissions::IPC_COMMANDS)
    )).expect("build application command permissions");
    #[cfg(windows)]
    {
        // The native regression example needs the same common-controls activation
        // context as the application; tauri-build embeds it only in the main binary.
        println!("cargo:rustc-link-arg-examples=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-examples=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
    }
}
