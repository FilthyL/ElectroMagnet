//! Puts the app's screens inside the engine, along with the licences of
//! everything it is built from. Fails if a library comes without a licence.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use serde_json::Value;

fn main() {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let screens = Path::new("../public").canonicalize().expect("the public folder is next to the engine folder");
    println!("cargo:rerun-if-changed={}", screens.display());
    for file in ["build.rs", "Cargo.lock", "../LICENSE", "licenses"] {
        println!("cargo:rerun-if-changed={file}");
    }

    let licences = out.join("licenses.txt");
    fs::write(&licences, collect_licences()).unwrap();
    let mut files = BTreeMap::from([("/licenses.txt".to_owned(), licences)]);
    walk(&screens, &screens, &mut files);
    let mut code = String::from("static ASSETS: &[(&str, &str, &[u8])] = &[\n");
    for (address, path) in files {
        let kind = match path.extension().and_then(|e| e.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("js") => "text/javascript; charset=utf-8",
            Some("webmanifest") => "application/manifest+json; charset=utf-8",
            Some("svg") => "image/svg+xml",
            Some("png") => "image/png",
            Some("webp") => "image/webp",
            Some("txt") => "text/plain; charset=utf-8",
            _ => continue,
        };
        code += &format!("({address:?}, {kind:?}, include_bytes!({:?})),\n", path.display().to_string());
    }
    fs::write(out.join("assets.rs"), code + "];").unwrap();
}

fn walk(root: &Path, folder: &Path, files: &mut BTreeMap<String, PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(root, &path, files);
        } else {
            let parts: Vec<_> = path.strip_prefix(root).unwrap().iter().map(|p| p.to_str().unwrap()).collect();
            files.insert(format!("/{}", parts.join("/")), path);
        }
    }
}

fn read(path: &Path) -> String {
    String::from_utf8_lossy(&fs::read(path).unwrap()).replace("\r\n", "\n").trim().to_owned()
}

fn collect_licences() -> String {
    let target = env::var("TARGET").unwrap();
    let run = Command::new(env::var("CARGO").unwrap())
        .args(["metadata", "--format-version=1", "--locked", "--filter-platform", &target])
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let data: Value = serde_json::from_slice(&run.stdout).unwrap();
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let packages: HashMap<_, _> = data["packages"].as_array().unwrap().iter().map(|p| (text(&p["id"]), p)).collect();
    let nodes: HashMap<_, _> = data["resolve"]["nodes"].as_array().unwrap().iter().map(|n| (text(&n["id"]), n)).collect();

    // Only what ends up in the app, not the tools used to build it.
    let root = text(&data["resolve"]["root"]);
    let mut used = BTreeSet::new();
    let mut left = vec![root.clone()];
    while let Some(id) = left.pop() {
        if !used.insert(id.clone()) {
            continue;
        }
        for dep in nodes[&id]["deps"].as_array().unwrap() {
            let is_macro = packages[&text(&dep["pkg"])]["targets"].as_array().unwrap().iter().any(|t| t["kind"][0] == "proc-macro");
            if !is_macro && dep["dep_kinds"].as_array().unwrap().iter().any(|k| k["kind"].is_null()) {
                left.push(text(&dep["pkg"]));
            }
        }
    }
    used.remove(&root);

    // Many libraries come with the very same text, so each text is shown once.
    let mut texts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for id in used {
        let package = packages[&id];
        let name = format!("{} {}", text(&package["name"]), text(&package["version"]));
        let folder = Path::new(package["manifest_path"].as_str().unwrap()).parent().unwrap();
        let mut found: Vec<_> = fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).filter(|p| {
            let file = p.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
            p.is_file() && ["licen", "copying", "notice", "copyright"].iter().any(|start| file.starts_with(start))
        }).collect();
        found.sort();
        if found.is_empty() {
            let licence = text(&package["license"]);
            assert!(!licence.is_empty(), "no licence found for {name}");
            let authors: Vec<_> = package["authors"].as_array().unwrap().iter().map(|a| text(a).split(" <").next().unwrap_or("").to_owned()).collect();
            let by = if authors.is_empty() { String::new() } else { format!("\nCopyright {}", authors.join(", ")) };
            texts.entry(format!("Licence: {licence}{by}")).or_default().insert(name);
        } else {
            for file in found {
                texts.entry(read(&file)).or_default().insert(name.clone());
            }
        }
    }
    let mut groups: Vec<_> = texts.into_iter().map(|(text, names)| (names.into_iter().collect::<Vec<_>>().join(", "), text)).collect();
    groups.sort();
    let own = [("ElectroMagnet".to_owned(), read(Path::new("../LICENSE"))), ("Rust standard library".to_owned(), read(Path::new("licenses/rust.txt")))];
    own.into_iter().chain(groups).map(|(names, text)| format!("{names}\n{}\n\n{text}\n", "=".repeat(names.chars().count().min(40)))).collect::<Vec<_>>().join("\n\n")
}
