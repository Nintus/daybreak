fn main() -> std::io::Result<()> {
    let icon = "../../Windows/Assets/Daymark.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-env-changed=DAYMARK_COMMIT");
    let mut resources = winresource::WindowsResource::new();
    resources.set_icon(icon).set("OriginalFilename", "Daymark.exe")
        .set("FileDescription", "Daymark Calendar")
        .set("ProductName", "Daymark")
        .set("LegalCopyright", "Daymark contributors");
    resources.compile()
}
