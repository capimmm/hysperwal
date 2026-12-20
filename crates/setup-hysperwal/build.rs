use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-changed=../../target/release/hysperwal.exe");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let payload_out = out_dir.join("hysperwal.exe.zlib");

    if env::var_os("CARGO_FEATURE_EMBED_PAYLOAD").is_some() {
        let exe_path = PathBuf::from("../../target/release/hysperwal.exe");
        let raw = fs::read(&exe_path).expect(
            "Build hysperwal in release mode first: cargo build --release -p hysperwal",
        );
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::with_capacity(raw.len() / 2), flate2::Compression::best());
        encoder.write_all(&raw).unwrap();
        let compressed = encoder.finish().unwrap();
        fs::write(&payload_out, compressed).unwrap();
    } else {
        let mut f = File::create(&payload_out).unwrap();
        f.write_all(&[]).unwrap();
    }

    // Resource compiling (icon/manifest) needs rc.exe, so it only runs on a Windows host.
    if !cfg!(windows) {
        return;
    }
    let mut res = winres::WindowsResource::new();
    res.set_icon("../../assets/icon.ico");
    res.set("ProductName", "Hysperwal Setup");
    res.set("CompanyName", "Hysperwal");
    res.set("ProductVersion", &std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    res.set("Comments", "Instalador do Hysperwal. Instala so na conta do usuario, sem administrador.");
    res.set("FileDescription", "Instalador do Hysperwal para Windows 10");
    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="*" name="Hysperwal.Setup" type="win32"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>"#,
    );
    res.compile().expect("Failed to compile installer resources");
}
