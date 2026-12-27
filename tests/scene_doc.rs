//! docs/scene.md の一覧が、コードの名前とずれていないかを確かめる。

use std::collections::BTreeSet;
use std::path::Path;

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn is_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// serde の `rename_all = "snake_case"` と同じ直し方。
fn snake(variant: &str) -> String {
    let mut s = String::new();
    for (i, c) in variant.char_indices() {
        if c.is_ascii_uppercase() && i > 0 {
            s.push('_');
        }
        s.push(c.to_ascii_lowercase());
    }
    s
}

/// JSON に出る型の、項目と選べる値の名前。`skip` の型は見ない。
fn names_in_types(source: &str, skip: &[&str]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut in_type = false;
    for line in source.lines() {
        if let Some(rest) = line
            .strip_prefix("pub enum ")
            .or_else(|| line.strip_prefix("pub struct "))
        {
            let name = rest.split([' ', '(', ';']).next().unwrap();
            in_type = rest.ends_with('{') && !skip.contains(&name);
        } else if line.starts_with('}') {
            in_type = false;
        } else if in_type {
            let line = line.trim();
            let word: String = line
                .strip_prefix("pub ")
                .unwrap_or(line)
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if word.starts_with(|c: char| c.is_ascii_uppercase()) {
                names.insert(snake(&word));
            } else if is_name(&word) {
                names.insert(word);
            }
        }
    }
    names
}

/// `self.yes("名前", ...)` のように、問いの名前を直に書いた所を拾う。
fn question_names(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for call in [".yes(", ".ask(", ".ask_team(", ".ask_level("] {
        for (at, _) in source.match_indices(call) {
            if let Some(rest) = source[at + call.len()..].trim_start().strip_prefix('"') {
                names.insert(rest.split('"').next().unwrap().to_string());
            }
        }
    }
    names
}

#[test]
fn lists_every_name() {
    let doc = read("docs/scene.md");
    let mut names = names_in_types(&read("src/scene.rs"), &["Id", "Person"]);
    names.extend(names_in_types(
        &read("src/ruling.rs"),
        &[
            "Outcome",
            "Question",
            "Choice",
            "Ruling",
            "Play",
            "Punishment",
        ],
    ));
    let mut questions = BTreeSet::new();
    for file in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/engine")).unwrap()
    {
        let source = std::fs::read_to_string(file.unwrap().path()).unwrap();
        questions.extend(question_names(&source));
    }
    // 拾い方が壊れて空になったまま通るのを防ぐ。
    assert!(names.contains("goalkeeper_crossed4_metre_line") && names.contains("by"));
    assert!(questions.contains("severity") && questions.contains("who_interfered"));
    names.extend(questions);

    let words: BTreeSet<&str> = doc
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .collect();
    let missing: Vec<&String> = names
        .iter()
        .filter(|n| !words.contains(n.as_str()))
        .collect();
    assert!(missing.is_empty(), "docs/scene.md に無い: {missing:?}");

    // 位置の側（court.rs の End）・JSON の値・出力の項目。
    let other = [
        "x0",
        "x40",
        "true",
        "false",
        "null",
        "type",
        "question",
        "status",
        "needs_judgment",
        "decided",
        "rulings",
    ];
    let gone: Vec<&str> = doc
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|s| is_name(s) && !names.contains(*s) && !other.contains(s))
        .collect();
    assert!(gone.is_empty(), "コードに無い: {gone:?}");
}
