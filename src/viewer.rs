//! ブラウザで見る 1 枚の HTML を書き出す。描き方は、プレーが viewer/index.html、並びが viewer/formation.html、
//! 両方に出る操作の項目が viewer/parts.css と viewer/parts.js。

use serde_json::Value;
use std::collections::BTreeMap;

use crate::court::{End, LENGTH};
#[cfg(not(target_arch = "wasm32"))]
use crate::formation::Formations;
#[cfg(not(target_arch = "wasm32"))]
use crate::moves::CastMove;
use crate::play::{Kind, Play, Point3, Target, Throw};
use crate::pose::{Joints, Motion};
use crate::scene::Team;

const PAGE: &str = include_str!("../viewer/index.html");
const SLOT: &str = "__PLAY__";
pub const FRAMES_PER_SECOND: f64 = 100.0;

pub fn html(play: &Play) -> String {
    let motion = Motion::new(play);
    let count = (play.duration * FRAMES_PER_SECOND).round() as u32;
    let frames: Vec<_> = (0..=count)
        .map(|n| motion.at(f64::from(n) / FRAMES_PER_SECOND))
        .collect();
    // 目印の名前から、誰のどの動作かを引く表。
    let actions: BTreeMap<_, _> = play
        .actions
        .iter()
        .map(|a| {
            let (by, kind) = match &a.kind {
                Kind::Catch { by, at, .. } => {
                    let picked_up = lying(play, *at);
                    (Some(by), if picked_up { "pick_up" } else { "catch" })
                }
                Kind::Throw(Throw { by, to, .. }) => match to {
                    Target::Goal => (Some(by), "shot"),
                    Target::Person(_) => (Some(by), "pass"),
                },
                Kind::Block { by, .. } => (Some(by), "block"),
                Kind::Save { by, .. } => (Some(by), "save"),
                Kind::Feint { by, .. } => (Some(by), "feint"),
                Kind::React { by, .. } => (Some(by), "react"),
                Kind::Touch { by, .. } => (Some(by), "touch"),
                Kind::BallInGoal { .. } => (None, "goal"),
                Kind::BallOut { .. } => (None, "out"),
                Kind::Whistle { .. } => (None, "whistle"),
                Kind::Foul { by, .. } => (Some(by), "foul"),
                Kind::Passive { by, .. } => (Some(by), "passive"),
            };
            (&a.id, serde_json::json!({ "by": by, "kind": kind }))
        })
        .collect();
    // 始めの名前と、攻守が入れ替わっている間の名前。
    let names: BTreeMap<_, _> = play
        .people
        .iter()
        .filter_map(|(p, b)| {
            let name = b.name.as_ref()?;
            Some((p, [name, b.turned_name.as_ref().unwrap_or(name)]))
        })
        .collect();
    // 始めに攻めているゴール。
    let attack = play.state.ball.possession.unwrap_or(Team::White);
    let goal = match play.state.positions.end(attack.other()) {
        End::X0 => 0.0,
        End::X40 => LENGTH,
    };
    // 審判ごとの、笛の鳴り始めと鳴り終わり。続けて吹くものは、1 つにまとめる。
    let whistles = play.signals.iter().filter(|s| !s.shows.blasts().is_empty());
    let whistles = whistles.map(|s| {
        let blasts = s.shows.blasts().iter();
        let blasts = blasts.map(|b| b.map(|t| s.at + t));
        (s.referee, blasts.collect())
    });
    let whistles: Vec<(usize, Vec<[f64; 2]>)> = whistles.collect();
    let mut data = serde_json::json!({
        "title": play.title,
        "goal": goal,
        "actions": actions,
        "marks": play.marks,
        "turns": play.turns(),
        "whistles": whistles,
        "names": names,
        "fps": FRAMES_PER_SECOND,
        "frames": frames,
    });
    to_millimetres(&mut data);
    embed(PAGE, SLOT, &data)
}

/// 1 人だけの動きの、1 コマ。
#[derive(Debug, Clone)]
pub struct Alone {
    pub body: Joints,
    pub ball: Option<Point3>,
}

/// 1 人ずつ動かした人を、プレーと同じページで見る。`marks` は、時刻のボタンにする名前と時刻。
/// `people` は名前とコマの並びで、最初の人を追う。`foes` は、その相手。相手がいれば、全員を真後ろから広く見るところから始める。
pub fn alone_html<Name: AsRef<str>>(
    title: &str,
    marks: &[(&str, f64)],
    people: &[(Name, Vec<Alone>)],
    foes: &[(Name, Vec<Alone>)],
) -> String {
    let who = |n: usize| match n.checked_sub(people.len()) {
        None => format!("white:{}", n + 1),
        Some(n) => format!("black:{}", n + 1),
    };
    let all = || people.iter().chain(foes).enumerate();
    let actions: BTreeMap<_, _> = marks
        .iter()
        .map(|(name, _)| (name, serde_json::json!({ "by": who(0), "kind": "alone" })))
        .collect();
    let marks: Vec<_> = marks
        .iter()
        .map(|(name, at)| (format!("{name}.at"), at))
        .collect();
    let names: BTreeMap<_, _> = all()
        .map(|(n, (name, _))| (who(n), [name.as_ref(); 2]))
        .collect();
    let count = all().map(|(_, (_, f))| f.len()).min().unwrap_or(0);
    let frames: Vec<_> = (0..count)
        .map(|at| {
            let here: BTreeMap<_, _> = all()
                .map(|(n, (_, frames))| (who(n), &frames[at].body))
                .collect();
            let balls: Vec<_> = all().map(|(_, (_, frames))| frames[at].ball).collect();
            serde_json::json!({ "people": here, "referees": [], "balls": balls })
        })
        .collect();
    let mut data = serde_json::json!({
        "title": title,
        "goal": LENGTH,
        "actions": actions,
        "marks": marks,
        "turns": [],
        "whistles": [],
        "names": names,
        "fps": FRAMES_PER_SECOND,
        "follow": (0..people.len()).map(who).collect::<Vec<_>>(),
        "wide": !foes.is_empty(),
        "frames": frames,
    });
    to_millimetres(&mut data);
    embed(PAGE, SLOT, &data)
}

/// その時刻の前に、ボールが誰の手にも無く、落ちていたか。
fn lying(play: &Play, at: f64) -> bool {
    let last = play.actions.iter().filter_map(|a| match &a.kind {
        Kind::Throw(s) => Some((s.release, false)),
        Kind::Catch { at, .. } => Some((*at, false)),
        Kind::Touch { at, .. }
        | Kind::BallInGoal { at, .. }
        | Kind::BallOut { at, .. }
        | Kind::Passive { at, .. } => Some((*at, true)),
        _ => None,
    });
    let last = last.filter(|(t, _)| *t < at);
    last.max_by(|a, b| a.0.total_cmp(&b.0))
        .is_some_and(|(_, lying)| lying)
}

/// チームごとの並びを、同じコートに重ねて見る。動きがあれば、それも再生できる。
#[cfg(not(target_arch = "wasm32"))]
pub fn formations_html(teams: &[Formations], moves: &[CastMove]) -> String {
    let page = include_str!("../viewer/formation.html");
    let data = serde_json::json!({ "teams": teams, "moves": moves });
    // 動きの計算と、棒人形にする所（src/page.rs）。build.rs が作る。
    let wasm = base64(include_bytes!(concat!(env!("OUT_DIR"), "/page.wasm")));
    embed(page, "__FORMATIONS__", &data).replace("__WASM__", &wasm)
}

#[cfg(not(target_arch = "wasm32"))]
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let bits = (0..3).fold(0, |sum, i| {
            sum << 8 | u32::from(three.get(i).copied().unwrap_or(0))
        });
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * i) & 63) as usize];
            text.push(if i <= three.len() {
                letter as char
            } else {
                '='
            });
        }
    }
    text
}

fn embed(page: &str, slot: &str, data: &Value) -> String {
    let page = page
        .replace("__PARTS_CSS__", include_str!("../viewer/parts.css"))
        .replace("__PARTS_JS__", include_str!("../viewer/parts.js"));
    // 題に </script> が入っても、データの途中で閉じないように。
    page.replace(slot, &data.to_string().replace("</", "<\\/"))
}

/// 1 mm より細かい桁は見えず、書くと 3 倍の大きさになる。
fn to_millimetres(v: &mut Value) {
    match v {
        Value::Number(n) => {
            if let Some(x) = n.as_f64() {
                *v = ((x * 1000.0).round() / 1000.0).into();
            }
        }
        Value::Array(a) => a.iter_mut().for_each(to_millimetres),
        Value::Object(o) => o.values_mut().for_each(to_millimetres),
        _ => {}
    }
}
