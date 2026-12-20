fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-changed=../../assets/ui/index.html");
    println!("cargo:rerun-if-changed=../../assets/ui/styles.css");
    println!("cargo:rerun-if-changed=../../assets/ui/app.js");

    // Resource compiling (icon/manifest) needs rc.exe, so it only runs on a Windows host.
    if !cfg!(windows) {
        return;
    }
    let mut res = winres::WindowsResource::new();
    res.set_icon("../../assets/icon.ico");
    res.set("ProductName", "Hysperwal");
    res.set("CompanyName", "Hysperwal");
    res.set("ProductVersion", &std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    res.set("Comments", "Papel de parede animado para Windows. Sem telemetria; instala so na conta do usuario.");
    res.set("FileDescription", "Hysperwal - Motor Nativo de Papeis de Parede");
    res.set("LegalCopyright", "Hysperwal");
    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="*" name="Hysperwal" type="win32"/>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>"#,
    );
    res.compile().expect("Failed to compile Windows resources");
}
