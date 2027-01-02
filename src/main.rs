//! `hb4`: 場面の JSON を標準入力（か、引数のファイル）で受け、判定の JSON を返す。

use std::io::Read;
use std::process::ExitCode;

use handball4agents::dots::{Floor, Order, Side};
use handball4agents::formation::Formations;
use handball4agents::moves;
use handball4agents::ruling::Outcome;

const USAGE: &str = "\
使い方: hb4 judge [場面.json]   （ファイルを省くと標準入力から読む）
        hb4 play プレー.json     （ブラウザで再生する HTML を出す）
        hb4 judge-play プレー.json （プレーから場面を取り出して裁く）
        hb4 steps 点の動き.json  （点の動きから、足と体の向きを出して、プレーの JSON にする）
        hb4 dots 守りの並び.json 攻めの並び.json 攻めの動き.json [ボタン...] （図のボタンを順に押したときの、点の動きを出す）
        hb4 formation 守りの並び.json [攻めの並び.json [攻めの動き.json]] （並びを切り替え、動きを再生して見る HTML を出す）

終了コード: 0 = 判定できた / 3 = 判断が足りない（question に答えて渡し直す）/ 1 = 場面が読めないか、成り立たない
ボタン: defense=5-1（守りの並び）・attack=2-4（攻めの並び）・steps=2（受けてから進む歩数）・aim=near_high（打つ人が狙う所。far_low・far_high・near_low・near_high・left_low・left_high・right_low・right_high・wide・lob（キーパーの頭の上を、山なりに越す））・feed=PV（次に打つ人が、打たずに、跳んで宙から出す相手）・guard=far_low（キーパーが手を出す側。wide と lob のほかは同じ）・move=すぐ打つ（センター）（決まった動き）・round=すぐ打つ（センター）（守っていた側も同じ動きで返す）・whole（ここから後のボタンを、間を飛ばさずに 1 本で出す）
場面の書き方と、使える出来事・状態・判断は docs/scene.md。プレーの書き方は docs/play.md、並びの書き方は docs/formation.md。";

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

fn read_play(path: &str) -> Result<handball4agents::play::Play, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path} を読めません: {e}"))?;
    handball4agents::play::parse(&text)
}

fn play(path: &str) -> Result<ExitCode, String> {
    println!("{}", handball4agents::viewer::html(&read_play(path)?));
    Ok(ExitCode::SUCCESS)
}

/// 守りの並び・攻めの並び・攻めの動きの順に読む。後ろの 2 つは無くてもよい。
fn read_formations(paths: &[&str]) -> Result<(Vec<Formations>, Vec<moves::CastMove>), String> {
    let read =
        |path: &str| std::fs::read_to_string(path).map_err(|e| format!("{path} を読めません: {e}"));
    let teams = paths
        .iter()
        .take(2)
        .map(|path| {
            handball4agents::formation::parse(&read(path)?).map_err(|e| format!("{path}: {e}"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if let [defense, attack] = &teams[..] {
        handball4agents::formation::check_against(defense, attack)?;
    }
    let moves = match paths.get(2) {
        Some(path) => handball4agents::moves::parse(&read(path)?)
            .and_then(|moves| handball4agents::moves::cast_all(&moves, &teams[1]))
            .map_err(|e| format!("{path}: {e}"))?,
        None => vec![],
    };
    Ok((teams, moves))
}

fn formation(paths: &[&str]) -> Result<ExitCode, String> {
    let (teams, moves) = read_formations(paths)?;
    println!(
        "{}",
        handball4agents::viewer::formations_html(&teams, &moves)
    );
    Ok(ExitCode::SUCCESS)
}

/// 図を開くとパス回しから始まるので、ここでも、パスを回してからボタンを順に押す。
fn dots(paths: &[&str], buttons: &[&str]) -> Result<ExitCode, String> {
    let (teams, moves) = read_formations(paths)?;
    let mut floor = Floor::new(teams, moves)?;
    let mut dots = floor.foresee(&Order::Circulate)?;
    let (each, whole) = match buttons.iter().position(|b| *b == "whole") {
        Some(n) => (&buttons[..n], Some(&buttons[n + 1..])),
        None => (buttons, None),
    };
    for button in each {
        dots = floor.foresee(&pressed(button)?)?;
    }
    if let Some(rest) = whole {
        let orders = rest.iter().map(|b| pressed(b));
        dots = floor.foresee_all(&orders.collect::<Result<Vec<_>, _>>()?)?;
    }
    print(&dots)?;
    Ok(ExitCode::SUCCESS)
}

fn pressed(button: &str) -> Result<Order, String> {
    let unknown = || format!("ボタン {button} が分かりません\n\n{USAGE}");
    let (what, value) = button.split_once('=').ok_or_else(unknown)?;
    let name = value.to_string();
    let place = |name: &str| serde_json::from_value(name.into()).map_err(|_| unknown());
    Ok(match what {
        "defense" => Order::Formation {
            side: Side::Defense,
            name,
        },
        "attack" => Order::Formation {
            side: Side::Attack,
            name,
        },
        "steps" => Order::Paces {
            steps: value.parse().map_err(|_| unknown())?,
        },
        "aim" => Order::Aim { to: place(value)? },
        "feed" => Order::Feed { to: name },
        "guard" => Order::Guard { to: place(value)? },
        "move" | "round" => Order::Move {
            name,
            back: what == "round",
            by: None,
            must_shoot: false,
            no_shot: false,
        },
        _ => return Err(unknown()),
    })
}

fn steps(path: &str) -> Result<ExitCode, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path} を読めません: {e}"))?;
    print(&handball4agents::steps::parse(&text)?.play())?;
    Ok(ExitCode::SUCCESS)
}

fn judge_play(path: &str) -> Result<ExitCode, String> {
    let judged = handball4agents::play_scene::judge(&read_play(path)?)?;
    print(&judged)?;
    Ok(exit_code(&judged.outcome))
}

fn print(answer: &impl serde::Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(answer).map_err(|e| e.to_string())?;
    println!("{text}");
    Ok(())
}

fn exit_code(outcome: &Outcome) -> ExitCode {
    match outcome {
        Outcome::Decided { .. } => ExitCode::SUCCESS,
        Outcome::NeedsJudgment { .. } => ExitCode::from(3),
    }
}

fn run() -> Result<ExitCode, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let text = match args[..] {
        ["judge"] => {
            let mut s = String::new();
            std::io::stdin()
                .read_to_string(&mut s)
                .map_err(|e| format!("標準入力を読めません: {e}"))?;
            s
        }
        ["judge", path] => {
            std::fs::read_to_string(path).map_err(|e| format!("{path} を読めません: {e}"))?
        }
        ["play", path] => return play(path),
        ["judge-play", path] => return judge_play(path),
        ["steps", path] => return steps(path),
        ["formation", ref paths @ ..] if (1..=3).contains(&paths.len()) => return formation(paths),
        ["dots", ref rest @ ..] if rest.len() >= 3 => return dots(&rest[..3], &rest[3..]),
        _ => return Err(USAGE.to_string()),
    };
    let scene =
        serde_json::from_str(&text).map_err(|e| format!("場面の JSON が読めません: {e}"))?;
    let outcome = handball4agents::judge(&scene)?;
    print(&outcome)?;
    Ok(exit_code(&outcome))
}
