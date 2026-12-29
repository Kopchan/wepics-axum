fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../site/assets/icon/app.ico");
        res.set("ProductName", "Wepics App");
        res.set("FileDescription", "Wepics \u{2014} Media Gallery");
        res.set("OriginalFilename", "wepics.exe");
        res.set("InternalName", "wepics");
        res.set("FileVersion", "0.3.0.0");
        res.set("ProductVersion", "0.3.0.0");
        res.compile().expect("compile Windows resources");
    }
}
