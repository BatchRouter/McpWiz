fn main() {
    println!("cargo:rerun-if-changed=assets/mcpwiz.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for binary in ["mwz", "mcpwiz", "mcpwiz-desktop"] {
            winresource::WindowsResource::new()
                .set_icon("assets/mcpwiz.ico")
                .set("CompanyName", "BatchRouter")
                .set("ProductName", "McpWiz")
                .set(
                    "FileDescription",
                    "McpWiz desktop setup and local MCP server",
                )
                .set("OriginalFilename", &format!("{binary}.exe"))
                .compile_for(binary)
                .expect("compile the McpWiz Windows icon resource");
        }
    }
}
