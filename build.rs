//! Checks that the two helper programs Kittiwake carries are there, and puts
//! the app's icon and version into kittiwake.exe.

use std::{env, fs, path::Path};

fn main() {
    // built in with `include_bytes!`, see `ears.rs` and `hands.rs`
    for helper in ["bin/ocellus.exe", "bin/cheep.exe"] {
        println!("cargo:rerun-if-changed={helper}");
        if !Path::new(helper).is_file() {
            panic!("{helper} is missing. Run scripts/helpers.ps1 first, see docs/development.md");
        }
    }
    println!("cargo:rerun-if-changed=assets/kittiwake.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let icon = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets").join("kittiwake.ico");
    let icon = icon.display().to_string().replace('\\', "/");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut n: Vec<u16> = version.split(['.', '-', '+']).filter_map(|p| p.parse().ok()).collect();
    n.resize(4, 0);
    let numbers = format!("{},{},{},{}", n[0], n[1], n[2], n[3]);
    // Resource 1 is the icon: Windows shows it for the program, GPUI puts it
    // on the windows, and the tray uses it too.
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Kittiwake"
      VALUE "FileVersion", "{version}"
      VALUE "OriginalFilename", "kittiwake.exe"
      VALUE "ProductName", "Kittiwake"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("kittiwake.rc");
    fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap();
}
