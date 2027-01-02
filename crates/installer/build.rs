fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../../assets/icons/color/app.ico");
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../assets/icons/color/app.ico");
        resource.set("ProductName", "Wepics Installer");
        resource.set("FileDescription", "Wepics Server installer");
        resource.set("LegalCopyright", "Wepics contributors");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=cannot embed the Windows icon: {err}");
        }
    }
}
