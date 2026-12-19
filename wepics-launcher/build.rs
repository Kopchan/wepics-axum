fn main() {
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../public/assets/icon/app.ico");
        resource.set("ProductName", "Wepics Launcher");
        resource.set("FileDescription", "Wepics Server launcher");
        resource.set("LegalCopyright", "Wepics contributors");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=cannot embed the Windows icon: {err}");
        }
    }
}
