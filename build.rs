// Windows: embed the icon, version info (so Windows shows "TabWheel", not "tabwheel.exe") and
// app.manifest (per-monitor DPI awareness, Windows 10/11 compatibility) as resources.
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/tabwheel.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let out = std::env::var("OUT_DIR").unwrap();
    let esc = |p: &Path| p.display().to_string().replace('\\', "\\\\");
    let icon = esc(&Path::new(&dir).join("assets").join("tabwheel.ico"));
    let manifest = esc(&Path::new(&dir).join("app.manifest"));
    let v = |k: &str| std::env::var(k).unwrap();
    let (major, minor, patch) = (v("CARGO_PKG_VERSION_MAJOR"), v("CARGO_PKG_VERSION_MINOR"), v("CARGO_PKG_VERSION_PATCH"));
    let version = v("CARGO_PKG_VERSION");
    let rc = format!(
        r#"1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "JoshuaSayo"
      VALUE "FileDescription", "TabWheel"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "TabWheel"
      VALUE "LegalCopyright", "Copyright (C) 2026 JoshuaSayo"
      VALUE "OriginalFilename", "TabWheel.exe"
      VALUE "ProductName", "TabWheel"
      VALUE "ProductVersion", "{version}"
      VALUE "Comments", "Alt+Tab, but it's a weapon wheel. Source and releases: https://github.com/JoshuaSayo/tabwheel"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let rc_path = Path::new(&out).join("tabwheel.rc");
    std::fs::write(&rc_path, rc).unwrap();
    embed_resource::compile(&rc_path, embed_resource::NONE).manifest_required().unwrap();
}
