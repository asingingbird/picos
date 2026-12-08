//! The Windows installer hooks (`windows/installer-hooks.nsh`) must list
//! every file association in `tauri.conf.json`: for one they miss, Tauri's
//! installer would make picos the class of that extension.

use std::collections::BTreeSet;
use std::path::Path;

type Associations = BTreeSet<(String, String)>;

fn read(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn config() -> serde_json::Value {
    serde_json::from_str(&read("tauri.conf.json")).expect("tauri.conf.json is JSON")
}

/// `(extension, class)` for every extension of every file association.
fn configured() -> Associations {
    let config = config();
    let associations = config["bundle"]["fileAssociations"]
        .as_array()
        .expect("fileAssociations is a list");
    associations
        .iter()
        .flat_map(|association| {
            let class = association["name"]
                .as_str()
                .expect("an association has a name");
            let extensions = association["ext"]
                .as_array()
                .expect("an association has extensions");
            extensions.iter().map(move |extension| {
                let extension = extension.as_str().expect("an extension is a string");
                (extension.to_owned(), class.to_owned())
            })
        })
        .collect()
}

/// `(extension, class)` for every line of `PICOS_FOR_EACH_ASSOCIATION`.
fn hooked(hooks: &str) -> Associations {
    hooks
        .lines()
        .filter_map(|line| {
            let arguments = line.trim().strip_prefix("!insertmacro ${MACRO} ")?;
            let mut quoted = arguments.split('"').filter(|part| !part.trim().is_empty());
            Some((quoted.next()?.to_owned(), quoted.next()?.to_owned()))
        })
        .collect()
}

#[test]
fn the_hooks_list_every_file_association() {
    let hooked = hooked(&read("windows/installer-hooks.nsh"));
    assert!(!hooked.is_empty(), "no associations found in the hooks");
    assert_eq!(hooked, configured());
}

#[test]
fn the_installer_includes_the_hooks() {
    assert_eq!(
        config()["bundle"]["windows"]["nsis"]["installerHooks"],
        "./windows/installer-hooks.nsh"
    );
}
