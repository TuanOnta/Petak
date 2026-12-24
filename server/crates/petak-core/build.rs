//! Turns the icon lists into Rust enums, so the server and the web app cannot disagree.

use std::{collections::BTreeSet, env, error::Error, fmt::Write, fs, path::Path};

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: String,
    name: String,
    group: String,
    building: Option<String>,
    kubernetes_kind: Option<String>,
}

fn main() -> Result<(), Box<dyn Error>> {
    let icons = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("../../../web/src/icons");
    let out = Path::new(&env::var("OUT_DIR")?).join("icons.rs");
    let mut code = String::new();

    let mut assets = read(&icons.join("assets.json"))?;
    // Unknown is not one of the known types. It keeps the name the source used.
    assets.retain(|entry| entry.id != "unknown");
    list(&mut code, "KnownType", "One entry of the asset icon list.", &assets)?;
    shapes(&mut code, &assets)?;
    kinds(&mut code, &assets)?;

    let technologies = read(&icons.join("technologies.json"))?;
    list(&mut code, "Technology", "One entry of the technology icon list.", &technologies)?;
    groups(&mut code, &technologies)?;

    fs::write(out, code)?;
    Ok(())
}

fn read(path: &Path) -> Result<Vec<Entry>, Box<dyn Error>> {
    println!("cargo::rerun-if-changed={}", path.display());
    let entries: Vec<Entry> = serde_json::from_str(&fs::read_to_string(path)?)?;
    let ids: BTreeSet<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
    if ids.len() != entries.len() {
        return Err(format!("{} has the same id twice", path.display()).into());
    }
    Ok(entries)
}

/// `key-value-store` becomes `KeyValueStore`, and `3d-printer` becomes `N3dPrinter`.
fn variant(id: &str) -> String {
    let mut name: String = id
        .split('-')
        .flat_map(|word| {
            let mut letters = word.chars();
            letters.next().map(|first| first.to_ascii_uppercase()).into_iter().chain(letters)
        })
        .collect();
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        name.insert(0, 'N');
    }
    name
}

fn list(code: &mut String, name: &str, about: &str, entries: &[Entry]) -> Result<(), Box<dyn Error>> {
    writeln!(
        code,
        "/// {about}\n#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]\npub enum {name} {{"
    )?;
    for entry in entries {
        writeln!(code, "    {},", variant(&entry.id))?;
    }
    writeln!(code, "}}\n\nimpl {name} {{\n    pub const ALL: &'static [{name}] = &[")?;
    for entry in entries {
        writeln!(code, "        {name}::{},", variant(&entry.id))?;
    }
    writeln!(code, "    ];\n\n    pub const fn id(self) -> &'static str {{\n        match self {{")?;
    for entry in entries {
        writeln!(code, "            {name}::{} => {:?},", variant(&entry.id), entry.id)?;
    }
    writeln!(
        code,
        "        }}\n    }}\n\n    /// The label for people.\n    pub const fn name(self) -> &'static str {{\n        match self {{"
    )?;
    for entry in entries {
        writeln!(code, "            {name}::{} => {:?},", variant(&entry.id), entry.name)?;
    }
    writeln!(code, "        }}\n    }}\n\n    pub fn from_id(id: &str) -> Option<Self> {{\n        match id {{")?;
    for entry in entries {
        writeln!(code, "            {:?} => Some({name}::{}),", entry.id, variant(&entry.id))?;
    }
    writeln!(code, "            _ => None,\n        }}\n    }}\n}}\n")?;
    Ok(())
}

fn shapes(code: &mut String, entries: &[Entry]) -> Result<(), Box<dyn Error>> {
    writeln!(
        code,
        "impl KnownType {{\n    /// The building that stands for this type.\n    pub const fn shape(self) -> Shape {{\n        match self {{"
    )?;
    for entry in entries {
        let shape = entry.building.as_deref().ok_or_else(|| format!("{} has no building", entry.id))?;
        writeln!(code, "            KnownType::{} => Shape::{},", variant(&entry.id), variant(shape))?;
    }
    writeln!(code, "        }}\n    }}\n}}\n")?;
    Ok(())
}

fn groups(code: &mut String, entries: &[Entry]) -> Result<(), Box<dyn Error>> {
    writeln!(
        code,
        "impl Technology {{\n    /// The part of the icon list it is in, such as `data`.\n    pub const fn group(self) -> &'static str {{\n        match self {{"
    )?;
    for entry in entries {
        writeln!(code, "            Technology::{} => {:?},", variant(&entry.id), entry.group)?;
    }
    writeln!(code, "        }}\n    }}\n}}\n")?;
    Ok(())
}

fn kinds(code: &mut String, entries: &[Entry]) -> Result<(), Box<dyn Error>> {
    writeln!(
        code,
        "impl KnownType {{\n    /// The Kubernetes kind this type stands for, when there is one.\n    pub const fn kubernetes_kind(self) -> Option<&'static str> {{\n        match self {{"
    )?;
    for entry in entries {
        let kind = entry.kubernetes_kind.as_deref();
        writeln!(code, "            KnownType::{} => {kind:?},", variant(&entry.id))?;
    }
    writeln!(code, "        }}\n    }}\n}}\n")?;
    Ok(())
}
