//! 並び: 6 人の始めに立つ所の JSON を読み、確かめる。書き方は docs/formation.md。

use crate::play::Side;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: u32 = 1;
pub(crate) const PEOPLE: usize = 6;
/// ゴールの中央から柱まで。
const POST: f64 = 1.5;
const GOAL_AREA: f64 = 6.0;
const HALF_LENGTH: f64 = 20.0;
const HALF_WIDTH: f64 = 10.0;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Formations {
    pub format: u32,
    pub title: String,
    /// 守りだけ。守る人から、攻めるときの名前。攻守が入れ替わると、この人になる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack_as: Option<BTreeMap<String, String>>,
    /// 攻めだけ。左手で投げる人。守るときも、同じ人は同じ手で投げる。
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub left_handed: BTreeSet<String>,
    pub formations: Vec<Formation>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Formation {
    pub name: String,
    /// 守りだけ。守る人から、離れずにつく相手（マンツーマン）。書かなければ、近い相手と組み、ボールの側へ寄る。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marks: Option<BTreeMap<String, String>>,
    /// 人の名前から、`[ゴールからの距離, 横]`。同じ名前は、並びが変わっても同じ人。
    pub spots: BTreeMap<String, [f64; 2]>,
}

/// 守りの並びが、この攻めを相手にできるか。
pub fn check_against(defense: &Formations, attack: &Formations) -> Result<(), String> {
    if attack.attack_as.is_some() {
        return Err("攻めるときの名前を書くのは守りだけです（守り、攻めの順に渡す）".into());
    }
    if !defense.left_handed.is_empty() {
        return Err("左手で投げる人を書くのは攻めだけです（守り、攻めの順に渡す）".into());
    }
    if let Some(f) = attack.formations.iter().find(|f| f.marks.is_some()) {
        return Err(format!(
            "{}: 相手につくのは守りだけです（守り、攻めの順に渡す）",
            f.name
        ));
    }
    // parse が、どの並びも人の名前が同じことを確かめている。
    let people = &attack.formations[0].spots;
    let attack_as = defense
        .attack_as
        .as_ref()
        .ok_or("守りに、攻めるときの名前（attack_as）がありません")?;
    if let Some(whom) = attack_as.values().find(|w| !people.contains_key(*w)) {
        return Err(format!("攻めるときの名前 {whom} が攻めにいません"));
    }
    for f in &defense.formations {
        for whom in f.marks.iter().flat_map(BTreeMap::values) {
            if !people.contains_key(whom) {
                return Err(format!("{}: 見る相手 {whom} が攻めにいません", f.name));
            }
        }
    }
    Ok(())
}

pub fn parse(text: &str) -> Result<Formations, String> {
    let all: Formations =
        serde_json::from_str(text).map_err(|e| format!("並びの JSON が読めません: {e}"))?;
    if all.format != FORMAT {
        return Err(format!(
            "形の版 {} は読めません（読めるのは {FORMAT}）",
            all.format
        ));
    }
    let first = all.formations.first().ok_or("並びが 1 つもありません")?;
    for (n, f) in all.formations.iter().enumerate() {
        f.check().map_err(|e| format!("{}: {e}", f.name))?;
        if !f.spots.keys().eq(first.spots.keys()) {
            return Err(format!("{}: 人の名前が {} と違います", f.name, first.name));
        }
        if all.formations[..n].iter().any(|g| g.name == f.name) {
            return Err(format!("{}: 同じ名前の並びが 2 つあります", f.name));
        }
    }
    if let Some(who) = all
        .left_handed
        .iter()
        .find(|w| !first.spots.contains_key(*w))
    {
        return Err(format!("左手で投げる {who} が並びにいません"));
    }
    if let Some(attack_as) = &all.attack_as {
        let names: BTreeSet<_> = attack_as.values().collect();
        if !attack_as.keys().eq(first.spots.keys()) || names.len() != PEOPLE {
            return Err("攻めるときの名前は、全員に 1 つずつ違うものを書く".into());
        }
    }
    Ok(all)
}

impl Formations {
    pub(crate) fn hand(&self, who: &str) -> Side {
        if self.left_handed.contains(who) {
            Side::Left
        } else {
            Side::Right
        }
    }

    /// 書類と同じ、並び 1 つを 1 行にした形。人は、`who` の順に並べる。
    pub fn text(&self, who: &[String]) -> String {
        let quoted = |s: &str| serde_json::Value::from(s).to_string();
        let each = |write: &dyn Fn(&String) -> String| {
            let all = who.iter().map(|w| format!("{}: {}", quoted(w), write(w)));
            format!("{{{}}}", all.collect::<Vec<_>>().join(", "))
        };
        let rows = self.formations.iter().map(|f| {
            let mut row = format!("    {{\"name\": {}, ", quoted(&f.name));
            if let Some(marks) = &f.marks {
                row += &format!("\"marks\": {}, ", each(&|w| quoted(&marks[w])));
            }
            let spot = |w: &String| {
                let [out, side] = f.spots[w];
                format!("[{out:.1}, {side:.1}]")
            };
            row + &format!("\"spots\": {}}}", each(&spot))
        });
        let rows = rows.collect::<Vec<_>>().join(",\n");
        let attack_as = self.attack_as.as_ref().map_or(String::new(), |names| {
            format!("  \"attack_as\": {},\n", each(&|w| quoted(&names[w])))
        });
        let left = who.iter().filter(|w| self.left_handed.contains(*w));
        let left = left.map(|w| quoted(w)).collect::<Vec<_>>().join(", ");
        let left_handed = if left.is_empty() {
            left
        } else {
            format!("  \"left_handed\": [{left}],\n")
        };
        format!(
            "{{\n  \"format\": {},\n  \"title\": {},\n{attack_as}{left_handed}  \"formations\": [\n{rows}\n  ]\n}}\n",
            self.format,
            quoted(&self.title)
        )
    }
}

impl Formation {
    fn check(&self) -> Result<(), String> {
        if self.spots.len() != PEOPLE {
            return Err(format!("{PEOPLE} 人を書く: {} 人", self.spots.len()));
        }
        if let Some(marks) = &self.marks {
            let whom: BTreeSet<_> = marks.values().collect();
            if !marks.keys().eq(self.spots.keys()) || whom.len() != PEOPLE {
                return Err("見る相手は、全員に 1 人ずつ違う人を書く".into());
            }
        }
        for (who, &[out, side]) in &self.spots {
            if !(GOAL_AREA..=HALF_LENGTH).contains(&out) {
                return Err(format!(
                    "{who}: ゴールからの距離は {GOAL_AREA}〜{HALF_LENGTH} m: {out}"
                ));
            }
            if side.abs() > HALF_WIDTH {
                return Err(format!("{who}: 横は ±{HALF_WIDTH} m まで: {side}"));
            }
            if side.abs() - POST > out {
                return Err(format!(
                    "{who}: ゴールから {out} m で横 {side} m の所はコートの外です"
                ));
            }
        }
        Ok(())
    }
}
