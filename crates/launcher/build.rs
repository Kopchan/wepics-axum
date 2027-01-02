fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../../assets/icons/mono/app.ico");
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/icons/mono/app.ico");
        resource.set("ProductName", "Wepics Launcher");
        resource.set("FileDescription", "Wepics Server launcher");
        resource.set("LegalCopyright", "Wepics contributors");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=cannot embed the Windows icon: {err}");
        }
    }
}
