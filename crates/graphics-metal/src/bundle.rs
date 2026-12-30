//! Unsigned Metal bundle resources from graphics/metal/{build,notices}.py at 126a1bf.

use std::{error::Error, ffi::OsString, fs, path::Path};

fn info_plist(name: &str, principal: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>io.github.cosmo.pectin.driver.Metal</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundlePackageType</key>
    <string>BNDL</string>
    <key>CFBundleShortVersionString</key>
    <string>2.0</string>
    <key>CFBundleVersion</key>
    <string>27</string>
    <key>NSPrincipalClass</key>
    <string>{principal}</string>
</dict>
</plist>
"#
    )
}

fn notices(sections: &[[OsString; 2]]) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut output = Vec::new();
    for [title, path] in sections {
        let path = Path::new(path);
        let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        // Python bytes.strip() also skips the vertical tab. Preserve every
        // original byte, including any trailing newlines, after this check.
        if bytes
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t'..=b'\r'))
        {
            return Err(format!("Empty license notice at {}", path.display()).into());
        }
        if !output.is_empty() {
            output.extend_from_slice(b"\n\n");
        }
        let title = title.to_str().ok_or("invalid notice title")?;
        output.extend_from_slice(title.as_bytes());
        output.extend_from_slice(b"\n\n");
        output.extend_from_slice(&bytes);
    }
    Ok(output)
}

pub fn stage(args: &[OsString]) -> Result<(), Box<dyn Error>> {
    let [bundle, name, principal, resource, sections @ ..] = args else {
        return Err("expected bundle, executable name, principal class and notice path".into());
    };
    let name = name.to_str().ok_or("invalid executable name")?;
    let principal = principal.to_str().ok_or("invalid principal class")?;
    let (sections, rest) = sections.as_chunks::<2>();
    if sections.is_empty() || !rest.is_empty() {
        return Err("expected notice title and file pairs".into());
    }
    let contents = Path::new(bundle).join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::write(contents.join("Info.plist"), info_plist(name, principal))?;
    let resource = Path::new(resource);
    fs::create_dir_all(resource.parent().ok_or("missing resource directory")?)?;
    fs::write(resource, notices(sections)?)?;
    Ok(())
}
