//! 攻めの決まった動き: パスと、ボールを持たずに走る人を役で書いた JSON を読み、確かめる。書き方は docs/formation.md。

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use crate::formation::Formations;

pub const FORMAT: u32 = 1;
pub(crate) const MOST_STEPS: u8 = 3;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Moves {
    pub format: u32,
    pub title: String,
    pub moves: Vec<Move>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Move {
    pub name: String,
    /// 始めの並び。
    pub formation: String,
    /// 人は、役の名前で書く。
    pub steps: Vec<Step>,
    pub casts: Vec<Cast>,
}

/// 役から、それをする人。同じ人が 2 つの役をしてもよい。
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cast {
    pub name: String,
    pub who: BTreeMap<String, String>,
}

/// 役に人を当てた動き。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CastMove {
    pub name: String,
    pub formation: String,
    /// 人は、並びの名前で書く。
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// 出す人と、受ける人。
    pub pass: [String; 2],
    /// パスを放した瞬間に走り出す人から、行き先。行き先は、始めの並びで誰（どの役）が立つ所かで書く。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runs: BTreeMap<String, String>,
    /// 受けて打つ人を見る守りの横へ入り、体で道をふさぐ人（スクリーン）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
    /// 受けた人が、受けてから次に放すまでに進む歩数。
    #[serde(default = "one_step")]
    pub carry: u8,
    /// 受けた人が、次に出さずにシュートを打つ。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shoot: bool,
}

/// 体の向きを変えて投げる足を踏み出すと、1 歩になる。
fn one_step() -> u8 {
    1
}

pub fn parse(text: &str) -> Result<Moves, String> {
    let all: Moves =
        serde_json::from_str(text).map_err(|e| format!("動きの JSON が読めません: {e}"))?;
    if all.format != FORMAT {
        return Err(format!(
            "形の版 {} は読めません（読めるのは {FORMAT}）",
            all.format
        ));
    }
    if all.moves.is_empty() {
        return Err("動きが 1 つもありません".into());
    }
    for (n, m) in all.moves.iter().enumerate() {
        if all.moves[..n].iter().any(|other| other.name == m.name) {
            return Err(format!("{}: 同じ名前の動きが 2 つあります", m.name));
        }
    }
    Ok(all)
}

/// 役に人を当て、この攻めの並びから終わりまで続けられることを確かめる。
pub fn cast_all(moves: &Moves, attack: &Formations) -> Result<Vec<CastMove>, String> {
    let mut all: Vec<CastMove> = vec![];
    for m in &moves.moves {
        if m.casts.is_empty() {
            return Err(format!("{}: 役をする人が書かれていません", m.name));
        }
        for cast in &m.casts {
            let name = format!("{}（{}）", m.name, cast.name);
            let made = m
                .cast(cast, &name)
                .and_then(|made| made.check(attack).map(|()| made))
                .map_err(|e| format!("{name}: {e}"))?;
            if all.iter().any(|other| other.name == name) {
                return Err(format!("{name}: 同じ名前が 2 つあります"));
            }
            all.push(made);
        }
    }
    Ok(all)
}

impl Move {
    fn cast(&self, cast: &Cast, name: &str) -> Result<CastMove, String> {
        let roles: BTreeSet<&String> = self
            .steps
            .iter()
            .flat_map(|s| {
                let runs = s.runs.keys().chain(s.runs.values());
                s.pass.iter().chain(runs).chain(&s.screen)
            })
            .collect();
        if !cast.who.keys().eq(roles.iter().copied()) {
            return Err(format!("人を当てる役は {roles:?} の全部です"));
        }
        let who = |role: &String| cast.who[role].clone();
        let steps = self
            .steps
            .iter()
            .map(|step| {
                let runs = &step.runs;
                let run: BTreeMap<_, _> = runs.iter().map(|(w, to)| (who(w), who(to))).collect();
                if run.len() != runs.len() {
                    return Err("走る 2 つの役を、同じ人がしています".to_string());
                }
                Ok(Step {
                    pass: step.pass.each_ref().map(who),
                    runs: run,
                    screen: step.screen.as_ref().map(who),
                    ..step.clone()
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(CastMove {
            name: name.into(),
            formation: self.formation.clone(),
            steps,
        })
    }
}

impl CastMove {
    /// `name` が、この動きか、人を当てる前のこの動きを指すか。
    pub fn is(&self, name: &str) -> bool {
        let cast = self.name.strip_prefix(name);
        cast.is_some_and(|cast| cast.is_empty() || cast.starts_with('（'))
    }

    fn check(&self, attack: &Formations) -> Result<(), String> {
        let spots = &attack
            .formations
            .iter()
            .find(|f| f.name == self.formation)
            .ok_or_else(|| format!("並び {} が攻めにありません", self.formation))?
            .spots;
        if self.steps.is_empty() {
            return Err("パスが 1 つもありません".into());
        }
        // 人から、今いる所。
        let mut places: BTreeMap<&str, &str> =
            spots.keys().map(|w| (w.as_str(), w.as_str())).collect();
        let mut holder: Option<&str> = None;
        let last = self.steps.len() - 1;
        if let Some(step) = self.steps[..last].iter().find(|s| s.shoot) {
            return Err(format!(
                "{} が打った後にパスがあります。shoot は最後のパスにだけ書けます",
                step.pass[1]
            ));
        }
        for Step {
            pass,
            runs,
            screen,
            carry,
            shoot,
        } in &self.steps
        {
            let [from, to] = pass;
            if let Some(who) = pass
                .iter()
                .chain(runs.keys())
                .chain(runs.values())
                .chain(screen)
                .find(|w| !spots.contains_key(*w))
            {
                return Err(format!("{who} が並び {} にいません", self.formation));
            }
            if from == to {
                return Err(format!("{from} が自分へパスを出しています"));
            }
            if let Some(holder) = holder.filter(|h| h != from) {
                return Err(format!(
                    "{from} はボールを持っていません（持つのは {holder}）"
                ));
            }
            if *carry > MOST_STEPS {
                return Err(format!(
                    "{to} が {carry} 歩進んでいます。持って進めるのは {MOST_STEPS} 歩までです（7:3）"
                ));
            }
            if runs.contains_key(to) {
                return Err(format!("{to} は受ける人なので、このパスでは走り出せません"));
            }
            if let Some(who) = screen {
                if !shoot {
                    return Err(format!(
                        "{who} が道をふさげるのは、受けた人が打つパスでだけです"
                    ));
                }
                // 動きの始めから、守りの背後で待つ。
                let joins = |s: &Step| s.pass.contains(who) || s.runs.contains_key(who);
                if self.steps.iter().any(joins) {
                    return Err(format!(
                        "{who} は、道をふさぐ動きの間、パスにも走りにも加われません"
                    ));
                }
            }
            for (who, place) in runs {
                places.insert(who, place);
            }
            if places.values().collect::<BTreeSet<_>>().len() != places.len() {
                return Err(format!(
                    "{from} から {to} へのパスの後、2 人が同じ所へ行きます"
                ));
            }
            holder = Some(to);
        }
        Ok(())
    }
}
