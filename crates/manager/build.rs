fn main() {
    // `sqlx::migrate!` embeds the migration list at compile time; make Cargo
    // rebuild when a migration file is added or changed.
    println!("cargo:rerun-if-changed=../server/migrations");
}
