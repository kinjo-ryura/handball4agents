//! skill は Codex（.agents/skills）と Claude Code（.claude/skills）で置き場が違うので、同じものを 2 か所に置く。

use std::collections::BTreeMap;
use std::path::Path;

fn tree(dir: &Path, root: &Path, files: &mut BTreeMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            tree(&path, root, files);
        } else {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            files.insert(name, std::fs::read(&path).unwrap());
        }
    }
}

#[test]
fn skills_are_the_same_for_codex_and_claude_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |dir: &str| {
        let dir = root.join(dir);
        let mut files = BTreeMap::new();
        tree(&dir, &dir, &mut files);
        files
    };
    let codex = read(".agents/skills");
    let claude = read(".claude/skills");
    assert!(codex.keys().any(|name| name.ends_with("SKILL.md")));
    assert_eq!(
        codex.keys().collect::<Vec<_>>(),
        claude.keys().collect::<Vec<_>>(),
        "片方にしか無い skill のファイルがある"
    );
    let differ: Vec<_> = codex
        .keys()
        .filter(|name| codex[*name] != claude[*name])
        .collect();
    assert!(
        differ.is_empty(),
        "中身が違う（片方を直したら、もう片方にも写す）: {differ:?}"
    );
}
