fn main() {
    // `sqlx::migrate!` embeds the migration list at compile time; make Cargo
    // rebuild when a migration file is added or changed.
    println!("cargo:rerun-if-changed=../migrations");
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/app.ico");
        resource.set("ProductName", "Wepics Launcher");
        resource.set("FileDescription", "Wepics Server launcher");
        resource.set("LegalCopyright", "Wepics contributors");
        if let Err(err) = resource.compile() {
            println!("cargo:warning=cannot embed the Windows icon: {err}");
        }
    }
}
