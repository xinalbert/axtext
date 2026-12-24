//! Per-user registration of axtext as a Windows file handler.

use std::borrow::Cow;
use std::ffi::OsString;
use std::io;

use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_SET_VALUE, REG_NONE},
    RegKey, RegValue,
};

const EXTENSIONS: &[&str] = &[
    ".txt",
    ".log",
    ".md",
    ".markdown",
    ".csv",
    ".tsv",
    ".json",
    ".jsonc",
    ".xml",
    ".yaml",
    ".yml",
    ".toml",
    ".ini",
];
const PROG_ID: &str = "com.xinalbert.axtext.Document.1";
const CLASSES_KEY: &str = r"Software\Classes";
const CAPABILITIES_KEY: &str = r"Software\axtext\Capabilities";
const REGISTERED_APPLICATIONS: &str = r"Software\RegisteredApplications";
const APP_NAME: &str = "axtext";
const EMPTY_REG_NONE: RegValue<'static> = RegValue {
    vtype: REG_NONE,
    bytes: Cow::Borrowed(&[]),
};

pub fn register() -> io::Result<()> {
    let mut executable = OsString::from("\"");
    executable.push(std::env::current_exe()?.as_os_str());
    executable.push("\"");
    let mut icon = executable.clone();
    icon.push(",0");
    let mut command = executable;
    command.push(" \"%1\"");

    let user = RegKey::predef(HKEY_CURRENT_USER);
    let (classes, _) = user.create_subkey(CLASSES_KEY)?;
    let (prog_id, _) = classes.create_subkey(PROG_ID)?;
    prog_id.set_value("", &"axtext document")?;
    prog_id.set_raw_value("AllowSilentDefaultTakeOver", &EMPTY_REG_NONE)?;
    prog_id
        .create_subkey("DefaultIcon")?
        .0
        .set_value("", &icon)?;
    prog_id
        .create_subkey(r"shell\open\command")?
        .0
        .set_value("", &command)?;

    let (capabilities, _) = user.create_subkey(CAPABILITIES_KEY)?;
    capabilities.set_value("ApplicationName", &APP_NAME)?;
    capabilities.set_value("ApplicationDescription", &"Edit text and code in axtext")?;
    capabilities.set_value("ApplicationIcon", &icon)?;
    let (associations, _) = capabilities.create_subkey("FileAssociations")?;
    for extension in EXTENSIONS {
        associations.set_value(extension, &PROG_ID)?;
        classes
            .create_subkey(format!(r"{extension}\OpenWithProgids"))?
            .0
            .set_raw_value(PROG_ID, &EMPTY_REG_NONE)?;
    }
    user.create_subkey(REGISTERED_APPLICATIONS)?
        .0
        .set_value(APP_NAME, &CAPABILITIES_KEY)?;
    notify_shell();
    Ok(())
}

pub fn unregister() -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    remove_value(&user, REGISTERED_APPLICATIONS, APP_NAME)?;
    for extension in EXTENSIONS {
        let path = format!(r"{CLASSES_KEY}\{extension}\OpenWithProgids");
        remove_value(&user, &path, PROG_ID)?;
    }
    ignore_missing(user.delete_subkey_all(CAPABILITIES_KEY))?;
    ignore_missing(user.delete_subkey_all(format!(r"{CLASSES_KEY}\{PROG_ID}")))?;
    notify_shell();
    Ok(())
}

fn remove_value(user: &RegKey, path: &str, name: &str) -> io::Result<()> {
    ignore_missing(
        user.open_subkey_with_flags(path, KEY_SET_VALUE)
            .and_then(|key| key.delete_value(name)),
    )
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn notify_shell() {
    // SAFETY: SHCNE_ASSOCCHANGED uses SHCNF_IDLIST and ignores both item pointers.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}
