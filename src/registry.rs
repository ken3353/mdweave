#![cfg(windows)]

use std::io;
use std::path::Path;

use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const PROG_ID: &str = "mdweave.markdown";
const EXTENSIONS: &[&str] = &[".md", ".markdown", ".txt"];

pub fn register(exe: &Path) -> io::Result<()> {
    let exe = exe.display();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu.create_subkey("Software\\Classes")?.0;

    let prog = classes.create_subkey(PROG_ID)?.0;
    prog.set_value("", &"Markdown Document")?;
    prog.set_value("FriendlyTypeName", &"Markdown Document")?;
    prog.create_subkey("DefaultIcon")?
        .0
        .set_value("", &format!("\"{exe}\",0"))?;
    prog.create_subkey("shell\\open\\command")?
        .0
        .set_value("", &format!("\"{exe}\" \"%1\""))?;
    for ext in EXTENSIONS {
        classes
            .create_subkey(format!("{ext}\\OpenWithProgids"))?
            .0
            .set_value(PROG_ID, &"")?;
    }

    let app = classes.create_subkey("Applications\\mdweave.exe")?.0;
    app.set_value("FriendlyAppName", &"mdweave")?;
    app.create_subkey("shell\\open\\command")?
        .0
        .set_value("", &format!("\"{exe}\" \"%1\""))?;
    let supported = app.create_subkey("SupportedTypes")?.0;
    for ext in EXTENSIONS {
        supported.set_value(ext, &"")?;
    }

    let capabilities = hkcu.create_subkey("Software\\mdweave\\Capabilities")?.0;
    capabilities.set_value("ApplicationName", &"mdweave")?;
    capabilities.set_value("ApplicationDescription", &"Markdown editor")?;
    let associations = capabilities.create_subkey("FileAssociations")?.0;
    for ext in EXTENSIONS {
        associations.set_value(ext, &PROG_ID)?;
    }
    hkcu.create_subkey("Software\\RegisteredApplications")?
        .0
        .set_value("mdweave", &"Software\\mdweave\\Capabilities")?;
    Ok(())
}

pub fn unregister() -> io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu.open_subkey("Software\\Classes")?;
    let _ = classes.delete_subkey_all(PROG_ID);
    let _ = classes.delete_subkey_all("Applications\\mdweave.exe");
    for ext in EXTENSIONS {
        if let Ok(key) = classes.open_subkey_with_flags(
            format!("{ext}\\OpenWithProgids"),
            winreg::enums::KEY_SET_VALUE,
        ) {
            let _ = key.delete_value(PROG_ID);
        }
    }
    if let Ok(key) = hkcu.open_subkey_with_flags(
        "Software\\RegisteredApplications",
        winreg::enums::KEY_SET_VALUE,
    ) {
        let _ = key.delete_value("mdweave");
    }
    let _ = hkcu.delete_subkey_all("Software\\mdweave");
    Ok(())
}
