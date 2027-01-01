//! 足から体を出す試し（src/footing.rs）を、棒人形のページにして標準出力へ出す。
//! `cargo run -q --example footing > <一時ファイル>.html`。`numbers` を付けると、ページの代わりに数字を出す。
//! `compare` を付けると、同じ足の着き方を今のプレーの再生に渡した人を、横に並べる。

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
    let facing: Vec<_> = (0..=(end * 10.0) as usize)
        .map(|n| n as f64 / 10.0)
        .map(|at| serde_json::json!({ "deg": walked.sample(at).facing, "at": at }))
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

fn main() {
    let wish = |at, speed, deg| Wish { at, speed, deg };
    let script = Script {
        height: 1.85,
        start: [6.0, 12.0],
        facing: 0.0,
        wishes: vec![
            wish(0.6, 5.0, 0.0),
            wish(3.0, 0.0, 0.0),
            wish(5.4, 4.5, 0.0),
            wish(7.2, 4.5, -60.0),
        ],
        duration: 9.0,
    };
    let walked = walk(&script);
    if std::env::args().nth(1).as_deref() == Some("numbers") {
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
    let names = ["動き出す", "止まる", "また動き出す", "切り返す"];
    let marks: Vec<_> = names
        .into_iter()
        .zip(script.wishes.iter().map(|w| w.at))
        .collect();
    let title = "足から体を出す試し: 構えから動き出す → 走る → 止まる → 切り返して走る";
    let mut people = vec![("新しい作り方", frames)];
    if std::env::args().nth(1).as_deref() == Some("compare") {
        people.push(("今の作り方", as_play(&walked, script.height, count)));
    }
    println!("{}", alone_html(title, &marks, &people));
}
