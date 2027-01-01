//! 文章の例（`tests/phrases.json`）を直した場面が、決めた順に問いを返し、決めた判定になるかを確かめる。
//!
//! 文章から場面へ直すのは Claude（`.claude/skills/judge-scene/`）で、ここでは確かめられない。
//! skill を変えたら、答えを見せていない Claude に `text` だけを渡し、場面と、聞いた問いを見比べる。

use std::collections::BTreeMap;
use std::path::Path;

use handball4agents::ruling::Outcome;
use handball4agents::scene::{Event, Scene, State};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Phrase {
    text: String,
    state: State,
    events: Vec<Event>,
    /// 文章にはっきり書いてあるので、聞かずに入れてよい判断。
    from_text: BTreeMap<String, Value>,
    /// 文章からは決まらず、ユーザーに聞く判断（聞く順）と、ここで仮に選ぶ答え。
    asks: Vec<Ask>,
    /// `人 種類 減る分数`。
    punishments: Vec<String>,
    /// 最後の判定の再開。`チーム スロー`。無ければ null。
    restart: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    key: String,
    answer: Value,
}

fn check(p: Phrase) -> Result<(), String> {
    let mut scene = Scene {
        state: p.state,
        events: p.events,
        judgments: BTreeMap::new(),
    };
    let mut asked = Vec::new();
    let outcome = loop {
        match handball4agents::judge(&scene)? {
            Outcome::NeedsJudgment { question, .. } => {
                let key = question.key;
                let answer = match p.from_text.get(&key) {
                    Some(v) => v,
                    None => {
                        let Some(a) = p.asks.iter().find(|a| a.key == key) else {
                            return Err(format!("想定に無い問い {key}"));
                        };
                        asked.push(key.clone());
                        &a.answer
                    }
                };
                scene.judgments.insert(key, answer.clone());
            }
            decided => break serde_json::to_value(decided).map_err(|e| e.to_string())?,
        }
    };
    let expected: Vec<&String> = p.asks.iter().map(|a| &a.key).collect();
    if asked.iter().collect::<Vec<_>>() != expected {
        return Err(format!("聞いた問い {asked:?}"));
    }
    if let Some(k) = p
        .from_text
        .keys()
        .find(|k| !scene.judgments.contains_key(*k))
    {
        return Err(format!("使われない from_text {k}"));
    }
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let rulings = outcome["rulings"].as_array().cloned().unwrap_or_default();
    let punishments: Vec<String> = rulings
        .iter()
        .flat_map(|r| r["punishments"].as_array().cloned().unwrap_or_default())
        .map(|p| {
            format!(
                "{} {} {}",
                text(&p["to"]),
                text(&p["kind"]),
                p["reduction_minutes"]
            )
        })
        .collect();
    if punishments != p.punishments {
        return Err(format!("罰則 {punishments:?}"));
    }
    let restart = rulings
        .last()
        .and_then(|r| r.get("restart"))
        .map(|r| format!("{} {}", text(&r["team"]), text(&r["throw"])));
    if restart != p.restart {
        return Err(format!("再開 {restart:?}"));
    }
    Ok(())
}

#[test]
fn phrases_become_rulings() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/phrases.json");
    let phrases: Vec<Phrase> =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(!phrases.is_empty());
    let failures: Vec<String> = phrases
        .into_iter()
        .filter_map(|p| {
            let text = p.text.clone();
            check(p).err().map(|e| format!("{text}: {e}"))
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// どの罰則になるかは、聞いた人が知りたい答え。選ばせずに、見えたことで聞く。
#[test]
fn level_questions_ask_what_was_seen() {
    for event in [
        r#"{"type": "foul", "by": "black:4", "on": "white:7"}"#,
        r#"{"type": "misconduct", "by": "black:4", "act": "other"}"#,
    ] {
        let scene: Scene = serde_json::from_str(&format!(
            r#"{{"state": {{"ball": {{"possession": "white"}}}}, "events": [{event}]}}"#
        ))
        .unwrap();
        let Outcome::NeedsJudgment { question, .. } = handball4agents::judge(&scene).unwrap()
        else {
            panic!("問いが返らない: {event}");
        };
        assert_eq!(question.key, "e1.severity");
        let seen = question.choices.iter().map(|c| c.meaning);
        for text in seen.chain([question.text.as_str()]) {
            for name in ["罰則", "警告", "退場", "失格", "段階"] {
                assert!(!text.contains(name), "{text}");
            }
        }
    }
}
