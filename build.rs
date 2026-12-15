fn main() {
    println!("cargo:rerun-if-changed=assets/mcpwiz.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/mcpwiz.ico")
            .set("CompanyName", "BatchRouter")
            .set("ProductName", "McpWiz")
            .set(
                "FileDescription",
                "Local Model Context Protocol server for the Wiz suite",
            )
            .set("OriginalFilename", "mcpwiz.exe")
            .compile_for("mcpwiz")
            .expect("compile the McpWiz Windows icon resource");
    }
}
