//! Static checks on scene files. Godot silently drops a misspelled property, and a missing
//! class becomes a placeholder, so both are looked up in the real class lists here.

use crate::engine;
use crate::process::temp_path;
use crate::project::{Project, read, walk};
use crate::report::{Problem, Result};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Properties Godot writes to scene files but leaves out of its class reference.
const UNDOCUMENTED: [&str; 3] = ["layout_mode", "anchors_preset", "script"];

#[derive(Debug, Default, Clone)]
struct Class {
    parent: String,
    members: HashSet<String>,
    methods: HashSet<String>,
    signals: HashSet<String>,
}

pub struct Classes {
    engine: HashMap<String, Class>,
    rust: HashMap<String, Class>,
}

impl Classes {
    /// Engine classes come from the reference in this repo, Rust ones from the built extension.
    pub fn load(project: &Project) -> Result<(Self, Vec<Problem>)> {
        let mut engine = HashMap::new();
        let mut dirs = vec![engine::repo().join("doc/classes")];
        for parent in ["modules", "platform"] {
            let parent = engine::repo().join(parent);
            for entry in fs::read_dir(&parent).map_err(|e| format!("{}: {e}", parent.display()))?.flatten() {
                dirs.push(entry.path().join("doc_classes"));
            }
        }
        for dir in dirs.iter().filter(|d| d.is_dir()) {
            read_classes(dir, &mut engine)?;
        }
        let out = temp_path("docs");
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let args = ["--headless", "--doctool", &out.to_string_lossy(), "--gdextension-docs"];
        let (_, problems) = engine::run(&project.godot, &args, Duration::from_secs(60))?;
        let mut rust = HashMap::new();
        read_classes(&out, &mut rust)?;
        let _ = fs::remove_dir_all(&out);
        Ok((Self { engine, rust }, problems))
    }

    pub fn rust_names(&self) -> Vec<&str> {
        let mut names: Vec<_> = self.rust.keys().map(String::as_str).collect();
        names.sort_unstable();
        names
    }

    pub fn has_method(&self, class: &str, method: &str) -> bool {
        self.any(class, |c| c.methods.contains(method))
    }

    fn get(&self, name: &str) -> Option<&Class> {
        self.rust.get(name).or_else(|| self.engine.get(name))
    }

    fn any(&self, class: &str, test: impl Fn(&Class) -> bool) -> bool {
        let mut next = self.get(class);
        while let Some(class) = next {
            if test(class) {
                return true;
            }
            next = self.get(&class.parent);
        }
        false
    }
}

fn read_classes(dir: &Path, into: &mut HashMap<String, Class>) -> Result<()> {
    for file in walk(dir, &["xml"])? {
        let text = read(&file)?;
        let mut name = String::new();
        let mut class = Class::default();
        for line in text.lines().map(str::trim_start) {
            let named = || attribute(line, "name").unwrap_or_default().to_owned();
            if line.starts_with("<class ") {
                name = named();
                class.parent = attribute(line, "inherits").unwrap_or_default().to_owned();
            } else if line.starts_with("<member ") {
                class.members.insert(named());
            } else if line.starts_with("<method ") {
                class.methods.insert(named());
            } else if line.starts_with("<signal ") {
                class.signals.insert(named());
            }
        }
        into.insert(name, class);
    }
    Ok(())
}

/// Value of `key="..."` in one line of XML or one `[section]` header.
fn attribute<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let mut from = 0;
    loop {
        let at = from + line[from..].find(key)?;
        let rest = &line[at + key.len()..];
        let starts_word = line[..at].ends_with([' ', '[']);
        if starts_word && let Some(value) = rest.strip_prefix("=\"") {
            return value.split('"').next();
        }
        from = at + key.len();
    }
}

#[derive(Default)]
struct Section<'a> {
    header: &'a str,
    line: u32,
    properties: Vec<(&'a str, u32)>,
}

/// Splits a text scene into sections, skipping over values that span several lines.
fn sections(text: &str) -> Vec<Section<'_>> {
    let mut all: Vec<Section> = Vec::new();
    let (mut depth, mut quoted) = (0i32, false);
    for (index, line) in text.lines().enumerate() {
        let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
        if depth == 0 && !quoted {
            if line.starts_with('[') {
                all.push(Section { header: line, line: number, properties: Vec::new() });
                continue;
            }
            if let (Some((key, _)), Some(section)) = (line.split_once(" = "), all.last_mut()) {
                section.properties.push((key.trim_matches('"'), number));
            }
        }
        let mut escaped = false;
        for c in line.chars() {
            match c {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                '[' | '(' | '{' if !quoted => depth += 1,
                ']' | ')' | '}' if !quoted => depth -= 1,
                _ => {}
            }
        }
    }
    all
}

pub fn check_scene(classes: &Classes, file: &str, text: &str) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut nodes: HashMap<String, &str> = HashMap::new();
    let sections = sections(text);
    for section in &sections {
        let header = section.header;
        let kind = header.trim_start_matches('[').split([' ', ']']).next().unwrap_or_default();
        if !matches!(kind, "node" | "sub_resource" | "gd_resource" | "connection") {
            continue;
        }
        if kind == "connection" {
            check_connection(classes, &nodes, file, section, &mut problems);
            continue;
        }
        let class = attribute(header, "type");
        if kind == "node" {
            let name = attribute(header, "name").unwrap_or_default();
            let path = match attribute(header, "parent") {
                None => ".".to_owned(),
                Some(".") => name.to_owned(),
                Some(parent) => format!("{parent}/{name}"),
            };
            if let Some(class) = class {
                nodes.insert(path, class);
            }
        }
        let Some(class) = class else { continue };
        if classes.get(class).is_none() {
            problems.push(
                Problem::error(format!("class `{class}` does not exist in Godot or in the Rust extension"))
                    .at(file, section.line),
            );
        } else if classes.rust.contains_key(class) {
            for (property, line) in &section.properties {
                let known = property.contains('/')
                    || UNDOCUMENTED.contains(property)
                    || classes.any(class, |c| c.members.contains(*property));
                if !known {
                    problems.push(
                        Problem::error(format!("`{class}` has no property `{property}`; Godot would drop it silently"))
                            .at(file, *line),
                    );
                }
            }
        }
    }
    problems
}

fn check_connection(
    classes: &Classes,
    nodes: &HashMap<String, &str>,
    file: &str,
    section: &Section,
    problems: &mut Vec<Problem>,
) {
    let get = |key| attribute(section.header, key).unwrap_or_default();
    let (signal, method) = (get("signal"), get("method"));
    // Nodes inside instanced scenes are not listed in this file, so they are skipped.
    if let Some(class) = nodes.get(get("from"))
        && classes.get(class).is_some()
        && !classes.any(class, |c| c.signals.contains(signal))
    {
        problems.push(Problem::error(format!("`{class}` has no signal `{signal}`")).at(file, section.line));
    }
    if let Some(class) = nodes.get(get("to"))
        && classes.rust.contains_key(*class)
        && !classes.any(class, |c| c.methods.contains(method))
    {
        problems.push(Problem::error(format!("`{class}` has no method `{method}`")).at(file, section.line));
    }
}

/// Every `res://` path written in scenes, settings and Rust code must exist.
pub fn check_paths(project: &Project) -> Result<Vec<Problem>> {
    let mut files = project.files(&["tscn", "tres", "godot"])?;
    files.extend(project.rust_files()?);
    let mut problems = Vec::new();
    for file in files {
        let text = read(&file)?;
        for (index, line) in text.lines().enumerate() {
            for part in line.split("res://").skip(1) {
                let path = part.split(['"', '\'']).next().unwrap_or_default();
                let path = path.split("::").next().unwrap_or_default();
                if path.is_empty() || path.contains(['{', '*']) || project.godot.join(path).exists() {
                    continue;
                }
                let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
                problems
                    .push(Problem::error(format!("res://{path} does not exist")).at(project.relative(&file), number));
            }
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes() -> Classes {
        let set = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<HashSet<_>>();
        let node = Class { signals: set(&["ready"]), members: set(&["name"]), ..Class::default() };
        let pulse =
            Class { parent: "Node".into(), members: set(&["limit"]), methods: set(&["tap"]), signals: set(&["done"]) };
        Classes {
            engine: HashMap::from([("Node".to_owned(), node)]),
            rust: HashMap::from([("Pulse".to_owned(), pulse)]),
        }
    }

    #[test]
    fn good_scene_passes() {
        let text = "[gd_scene format=3]\n\n[node name=\"A\" type=\"Node\"]\ntext = \"two\nlimitt = 3\"\n\n[node name=\"B\" type=\"Pulse\" parent=\".\"]\nlimit = 2\nmetadata/x = 1\n\n[connection signal=\"ready\" from=\".\" to=\"B\" method=\"tap\"]\n";
        assert!(check_scene(&classes(), "a", text).is_empty());
    }

    #[test]
    fn each_mistake_is_found_on_its_line() {
        let text = "[node name=\"A\" type=\"Nodde\"]\n[node name=\"B\" type=\"Pulse\" parent=\".\"]\nlimitt = 2\n[connection signal=\"done2\" from=\"B\" to=\"B\" method=\"tapp\"]\n";
        let lines: Vec<_> = check_scene(&classes(), "a", text).iter().map(|p| p.line).collect();
        assert_eq!(lines, [Some(1), Some(3), Some(4), Some(4)]);
    }
}
