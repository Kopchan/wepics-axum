fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=../../assets/icons/color/app.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/color/app.ico");
        res.set("ProductName", "Wepics App");
        res.set("FileDescription", "Wepics \u{2014} Media Gallery");
        res.set("OriginalFilename", "wepics.exe");
        res.set("InternalName", "wepics");
        res.set("FileVersion", concat!(env!("CARGO_PKG_VERSION"), ".0"));
        res.set("ProductVersion", concat!(env!("CARGO_PKG_VERSION"), ".0"));
        res.compile().expect("compile Windows resources");
    }
}
