//! The fonts BIMCraft carries and what every package owes with them: the notice, and the licence text beside each font (the SIL Open
//! Font License asks for both with every copy). IBM Plex is built into the core (`text.rs`) and Inter into the desktop's executable. These
//! tests only read the files of the source, as the ones for the Revit reader's notice do (`crates/rvt/src/tests`), so they hold
//! whichever front end is in the tree.
//!
//! They live in this crate because the core may not depend on the updater (the network rule), which holds the one SHA-256 the
//! workspace's tests can reach, and a crate of the root workspace runs in `ci.yml` on every change to the packaging scripts.
//! Scripts are held to the fonts' names, never to their order or to the lines around them: a script may be reworked as long as it
//! still says which licences it ships.

// A test target of its own: the workspace's lints allow these in `#[cfg(test)]` modules, as in `crates/plugin/tests`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// IBM Plex's folders in `assets/fonts` and their files, which the core includes. Inter's file is Rune's, built into the executable
/// from Rune's own sources: only its licence is in this repository.
const PLEX: [(&str, &str); 2] = [("ibm-plex-sans", "IBMPlexSans-Variable.ttf"), ("ibm-plex-mono", "IBMPlexMono-Regular.ttf")];
const INTER: &str = "inter";

/// Whether `text` has `name` standing alone, so `inter` is found in `for font in ibm-plex-sans inter; do` and in `fonts\inter\OFL.txt`
/// and not in `interface`.
fn names(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(at, _)| {
        let alone = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
        alone(text[..at].chars().next_back()) && alone(text[at + name.len()..].chars().next())
    })
}

#[test]
fn a_name_stands_alone_in_a_script() {
    assert!(names("for font in ibm-plex-sans inter; do", "inter"));
    assert!(names("Source=\"assets\\fonts\\inter\\OFL.txt\"", "assets\\fonts\\inter\\OFL.txt"));
    assert!(names("inter", "inter"));
    assert!(!names("the interface", "inter"));
    assert!(!names("an Inter font", "inter"), "a name is found in its own case");
    assert!(!names("", "inter"));
}

#[test]
fn the_notice_names_the_plex_fonts_the_core_holds_and_each_has_its_licence_beside_it() {
    let notice = read("NOTICE");
    for (dir, file) in PLEX {
        let sum: String = bimcraft_update::sha256_file(&root().join("assets/fonts").join(dir).join(file))
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert!(notice.contains(file) && notice.contains(&sum), "NOTICE names {file} by its sha256, {sum}");
        let ofl = read(&format!("assets/fonts/{dir}/OFL.txt"));
        assert!(ofl.starts_with("Copyright © 2017 IBM Corp. with Reserved Font Name \"Plex\""), "{dir}'s notice");
        assert!(ofl.contains("SIL OPEN FONT LICENSE Version 1.1"), "{dir}'s licence text");
    }
    for words in [
        "Copyright (c) 2017 IBM Corp. with Reserved Font Name \"Plex\"",
        "SIL Open Font License, Version 1.1",
        "Version 3.201",
        "Version 2.3",
    ] {
        assert!(notice.contains(words), "NOTICE says `{words}`");
    }
}

#[test]
fn the_notice_names_inter_and_it_has_its_licence_beside_it() {
    let ofl = read("assets/fonts/inter/OFL.txt");
    let copyright = "Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)";
    assert!(ofl.starts_with(copyright), "Inter's notice");
    assert!(ofl.contains("SIL OPEN FONT LICENSE Version 1.1"), "Inter's licence text");
    let notice = read("NOTICE");
    for words in [copyright, "fonts/inter/OFL.txt", "SIL Open Font License, Version 1.1"] {
        assert!(notice.contains(words), "NOTICE says `{words}`");
    }
}

/// What each script that makes a package must say to ship the notice, apart from the fonts' names (`SPELLED` below). The Linux packages, the
/// macOS app and the macOS command line zip are given their docs by `copy_docs`; the AppImage keeps what it was staged with (it once
/// dropped share/doc), the deb and the rpm take the whole share tree, and Flatpak copies share/doc.
const SHIPS_THE_NOTICE: [(&str, &str); 9] = [
    ("packaging/env.sh", "NOTICE"),
    ("packaging/linux/package.sh", "copy_docs"),
    ("packaging/linux/nfpm.yaml", "usr/share/"),
    ("packaging/linux/arch-package.sh", "NOTICE"),
    ("packaging/linux/flatpak/io.github.ipedrax.bimcraft.bundle.yml", "share/doc/bimcraft"),
    ("packaging/macos/package.sh", "copy_docs"),
    ("packaging/windows/bimcraft.wxs", "Source=\"NOTICE\""),
    ("packaging/windows/portable.ps1", "NOTICE"),
    ("packaging/windows/check-install.ps1", "NOTICE"),
];

/// The scripts that list the fonts' licences one by one, and how each writes the path of one font's (`{}` is the font's folder).
const SPELLED: [(&str, &str); 5] = [
    ("packaging/env.sh", "{}"),
    ("packaging/linux/arch-package.sh", "{}"),
    ("packaging/windows/bimcraft.wxs", "assets\\fonts\\{}\\OFL.txt"),
    ("packaging/windows/portable.ps1", "fonts\\{}\\OFL.txt"),
    ("packaging/windows/check-install.ps1", "fonts\\{}\\OFL.txt"),
];

fn every_script_spells(folders: &[&str]) {
    for (file, path) in SPELLED {
        let text = read(file);
        for folder in folders {
            let want = path.replace("{}", folder);
            assert!(names(&text, &want), "{file} must ship the licence of {folder}, as `{want}`");
        }
        assert!(text.contains("OFL.txt"), "{file} ships the licences by their file name");
    }
}

#[test]
fn every_package_ships_the_notice_and_the_licences_of_the_plex_fonts() {
    for (file, want) in SHIPS_THE_NOTICE {
        assert!(read(file).contains(want), "{file} must say `{want}`");
    }
    every_script_spells(&PLEX.map(|(dir, _)| dir));
    assert!(!read("packaging/linux/package.sh").contains("rm -rf \"$APPDIR/usr/share/doc\""), "the AppImage ships its docs");
}

/// Rune's executable holds Inter, so a package of it owes Inter's licence as it owes Plex's. The scripts say so only once the
/// packages carry Rune.
#[test]
fn every_package_ships_the_licence_of_inter() {
    every_script_spells(&[INTER]);
}

/// A folder of one test's own, removed when it goes out of scope, a failed assert too. The name is the test's, for tests run side by side.
#[cfg(unix)]
struct Scratch(PathBuf);

#[cfg(unix)]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `copy_docs` of `packaging/env.sh` into a new folder and returns it with the guard that removes it.
#[cfg(unix)]
fn copy_docs(test: &str) -> (Scratch, PathBuf) {
    let dir = std::env::temp_dir().join(format!("bimcraft-notices-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = dir.join("doc");
    std::fs::create_dir_all(&out).unwrap();
    let scratch = Scratch(dir.clone());
    let status = std::process::Command::new("bash")
        .current_dir(root())
        .args(["-c", ". packaging/env.sh && copy_docs \"$1\"", "bash"])
        .arg(&out)
        .env("DIST", dir.join("dist"))
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .status()
        .unwrap();
    assert!(status.success(), "copy_docs");
    (scratch, out)
}

#[cfg(unix)]
#[test]
fn copy_docs_puts_the_notice_and_the_plex_licences_where_the_notice_says_they_are() {
    let (_scratch, out) = copy_docs("plex");
    for file in ["README.md", "LICENSE-MIT", "LICENSE-APACHE", "NOTICE"] {
        assert!(out.join(file).is_file(), "{file}");
    }
    for (dir, _) in PLEX {
        let copy = std::fs::read_to_string(out.join("fonts").join(dir).join("OFL.txt")).unwrap();
        assert_eq!(copy, read(&format!("assets/fonts/{dir}/OFL.txt")), "fonts/{dir}/OFL.txt");
    }
    assert!(read("NOTICE").contains("fonts/ibm-plex-sans/OFL.txt"), "and NOTICE names that place");
}

#[cfg(unix)]
#[test]
fn copy_docs_puts_the_licence_of_inter_where_the_notice_says_it_is() {
    let (_scratch, out) = copy_docs("inter");
    let copy = std::fs::read_to_string(out.join("fonts").join(INTER).join("OFL.txt")).unwrap();
    assert_eq!(copy, read("assets/fonts/inter/OFL.txt"), "fonts/inter/OFL.txt");
}
