//! 足から体を出す試し（src/footing.rs）を、棒人形のページにして標準出力へ出す。
//! `cargo run -q --example footing > <一時ファイル>.html`。`numbers` を付けると、ページの代わりに数字を出す。
//! `compare` を付けると、同じ足の着き方を今のプレーの再生に渡した人を、横に並べる。
//! その後ろに「秒,速さ,向き」を並べると、決まった動きの代わりに、それをする（例: `numbers 0.5,1.3,0 3,0,0`）。

use handball4agents::footing::{Script, Walk, Wish, walk};
use handball4agents::play;
use handball4agents::pose::{Joints, Motion};
use handball4agents::viewer::{FRAMES_PER_SECOND, alone_html};

/// 並べる人を横へ離す幅（m）。
const APART: f64 = 2.5;

/// 同じ足の着き方を、プレーの再生（先に足を決めて、腰を足の上に通す）に渡した動き。
fn as_play(walked: &Walk, height: f64, count: usize) -> Vec<Joints> {
    const TOE_TO_ANKLE: f64 = 0.22;
    let end = walked.duration();
    let feet: Vec<_> = walked
        .contacts
        .iter()
        .filter(|c| c.down < end)
        .map(|c| {
            let (sin, cos) = c.deg.to_radians().sin_cos();
            let toe = [
                c.spot[0] + TOE_TO_ANKLE * cos,
                c.spot[1] + TOE_TO_ANKLE * sin + APART,
            ];
            serde_json::json!({
                "foot": (["left", "right"][c.side]), "toe": toe, "deg": c.deg,
                "down": c.down, "up": c.up.min(end),
            })
        })
        .collect();
    // プレーの再生は角度をそのままつなぐので、±180 度をまたいでも続いた角度で渡す。
    let mut deg = walked.sample(0.0).facing;
    let facing: Vec<_> = (0..=(end * 10.0) as usize)
        .map(|n| {
            let at = n as f64 / 10.0;
            deg += (walked.sample(at).facing - deg + 540.0).rem_euclid(360.0) - 180.0;
            serde_json::json!({ "deg": deg, "at": at })
        })
        .collect();
    let text = serde_json::json!({
        "format": 1,
        "title": "",
        "state": { "period": "second_half", "remaining_seconds": 900, "ball": { "possession": "white" } },
        "people": { "white:1": { "height": height, "feet": feet, "facing": facing } },
        "actions": [],
    });
    let parsed = play::parse(&text.to_string()).expect("足の着き方がプレーとして読める");
    let motion = Motion::new(&parsed);
    let who = *parsed.people.keys().next().expect("1 人いる");
    (0..=count)
        .map(|n| {
            motion
                .at(n as f64 / FRAMES_PER_SECOND)
                .people
                .remove(&who)
                .expect("その人のコマ")
        })
        .collect()
}

/// 見せる動き。
fn story() -> Vec<(String, Wish)> {
    [
        ("走り出す", 0.6, 5.0, 0.0),
        ("止まる", 2.6, 0.0, 0.0),
        ("また走り出す", 4.4, 4.5, 0.0),
        ("斜めへ切り返す", 6.1, 4.5, -60.0),
        ("真後ろへ切り返す", 7.8, 4.5, 120.0),
        ("また止まる", 10.0, 0.0, 0.0),
        ("歩く", 11.6, 1.3, 120.0),
        ("歩きから走る", 14.2, 4.5, 120.0),
    ]
    .map(|(name, at, speed, deg)| (name.to_owned(), Wish { at, speed, deg }))
    .into()
}

/// 「秒,速さ,向き」から、したいこと 1 つ。
fn named(text: &str) -> (String, Wish) {
    let n: Vec<f64> = text.split(',').filter_map(|n| n.parse().ok()).collect();
    let [at, speed, deg] = n[..] else {
        panic!("{text}: 「秒,速さ,向き」で書く");
    };
    (format!("{at} 秒"), Wish { at, speed, deg })
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let wishes = match &std::env::args().skip(2).collect::<Vec<_>>()[..] {
        [] => story(),
        given => given.iter().map(|text| named(text)).collect(),
    };
    let script = Script {
        height: 1.85,
        start: [6.0, 12.0],
        facing: 0.0,
        duration: wishes.last().map_or(0.0, |(_, w)| w.at) + 2.0,
        wishes: wishes.iter().map(|(_, w)| *w).collect(),
    };
    let walked = walk(&script);
    if mode == "numbers" {
        for c in &walked.contacts {
            let body = walked.sample(c.down);
            let ahead = (c.spot[0] - body.at[0]).hypot(c.spot[1] - body.at[1]);
            let side = ["左", "右"][c.side];
            println!(
                "{side} {:.2}〜{:.2} 秒 [{:.2}, {:.2}] 体から {ahead:.2} m",
                c.down, c.up, c.spot[0], c.spot[1]
            );
        }
        for n in 0..=(walked.duration() * 10.0) as usize {
            let t = n as f64 / 10.0;
            let s = walked.sample(t);
            let speed = s.velocity[0].hypot(s.velocity[1]);
            let way = s.velocity[1].atan2(s.velocity[0]).to_degrees();
            println!(
                "{t:.1} 秒 [{:.2}, {:.2}] {speed:.2} m/秒 {way:.0} 度 腰 {:.2} m",
                s.at[0], s.at[1], s.height
            );
        }
        return;
    }
    let count = (walked.duration() * FRAMES_PER_SECOND).round() as usize;
    let frames: Vec<_> = (0..=count)
        .map(|n| walked.joints(n as f64 / FRAMES_PER_SECOND))
        .collect();
    let marks: Vec<_> = wishes.iter().map(|(n, w)| (n.as_str(), w.at)).collect();
    let title = "足から体を出す試し";
    let mut people = vec![("新しい作り方", frames)];
    if mode == "compare" {
        people.push(("今の作り方", as_play(&walked, script.height, count)));
    }
    println!("{}", alone_html(title, &marks, &people));
}
