fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.ico");
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_optional().unwrap();
    // wlanapi.dll only on first use: Windows Server without the Wireless LAN Service has none, and a missing import
    // stopped the exe before main (#390). Every Wlan* call asks winrust_common::wlan_api() first.
    println!("cargo:rustc-link-arg=/DELAYLOAD:wlanapi.dll");
    // The graphics backend, file chooser and device panels are optional paths.
    // Keep their DLL initialization out of the default GDI Start menu launch.
    for dll in ["d2d1", "dwrite", "dxgi", "setupapi", "comdlg32", "iphlpapi", "version", "secur32"] {
        println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg=delayimp.lib");
}
