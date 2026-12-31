//! formations/ のデータが書き方どおりに読め、成り立たない並びを断ることを確かめる。

use handball4agents::{formation, moves, viewer};

const DEFENSE: &str = include_str!("../formations/defense.json");
const ATTACK: &str = include_str!("../formations/attack.json");
const MOVES: &str = include_str!("../formations/moves.json");

fn refused(from: &str, to: &str) -> String {
    let text = DEFENSE.replacen(from, to, 1);
    assert_ne!(text, DEFENSE, "{from} がありません");
    formation::parse(&text).unwrap_err()
}

#[test]
fn defense_has_six_formations() {
    let all = formation::parse(DEFENSE).unwrap();
    let names: Vec<_> = all.formations.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["6-0", "5-1", "3-2-1", "4-2", "3-3", "マンツーマン"]);
}

#[test]
fn attack_has_one_or_two_pivots() {
    let all = formation::parse(ATTACK).unwrap();
    let pivots: Vec<_> = all
        .formations
        .iter()
        .map(|f| {
            let near = f.spots.values().filter(|s| s[0] < 7.0).count();
            (f.name.as_str(), near)
        })
        .collect();
    assert_eq!(pivots, [("3-3", 1), ("2-4", 2), ("3-3 ポスト2人", 2)]);
}

#[test]
fn formations_that_cannot_stand_are_refused() {
    assert!(refused("[6.6, 6.2]", "[5.9, 6.2]").contains("ゴールからの距離"));
    assert!(refused("[6.6, 6.2]", "[6.6, 10.5]").contains("横は"));
    assert!(refused("[6.6, 6.2]", "[6.6, 8.2]").contains("コートの外"));
    assert!(refused("\"L1\": [6.6, 6.2], ", "").contains("6 人"));
    assert!(refused("\"L1\": [", "\"L9\": [").contains("人の名前"));
    assert!(refused("\"5-1\"", "\"6-0\"").contains("2 つあります"));
    assert!(refused("\"L1\": \"RW\"", "\"L1\": \"RB\"").contains("見る相手"));
    assert!(refused("\"L1\": \"LW\"", "\"L1\": \"LB\"").contains("攻めるときの名前"));
}

#[test]
fn only_the_defense_marks_people_who_are_there() {
    let defense = formation::parse(DEFENSE).unwrap();
    let mut attack = formation::parse(ATTACK).unwrap();
    formation::check_against(&defense, &attack).unwrap();
    assert!(
        formation::check_against(&attack, &defense)
            .unwrap_err()
            .contains("守りだけ")
    );
    let mut alone = defense.clone();
    alone.attack_as = None;
    assert!(
        formation::check_against(&alone, &attack)
            .unwrap_err()
            .contains("attack_as")
    );
    for f in &mut attack.formations {
        let spot = f.spots.remove("RW").unwrap();
        f.spots.insert("XX".into(), spot);
    }
    assert!(
        formation::check_against(&defense, &attack)
            .unwrap_err()
            .contains("RW が攻めにいません")
    );
}

/// 右側から打つ 2 人が左手で投げる。書類に戻しても、残る。
#[test]
fn only_the_attack_says_who_is_left_handed() {
    let attack = formation::parse(ATTACK).unwrap();
    assert!(attack.left_handed.iter().eq(["RB", "RW"]));
    let who: Vec<_> = attack.formations[0].spots.keys().cloned().collect();
    let again = formation::parse(&attack.text(&who)).unwrap();
    assert_eq!(again.left_handed, attack.left_handed);
    let nobody = ATTACK.replace(r#"["RW", "RB"]"#, r#"["RW", "XX"]"#);
    let e = formation::parse(&nobody).unwrap_err();
    assert!(e.contains("左手で投げる XX"), "{e}");
    let mut defense = formation::parse(DEFENSE).unwrap();
    defense.left_handed.insert("L1".into());
    let e = formation::check_against(&defense, &attack).unwrap_err();
    assert!(e.contains("左手で投げる人を書くのは攻めだけ"), "{e}");
}

#[test]
fn formations_become_one_page() {
    let mut all = formation::parse(DEFENSE).unwrap();
    all.title = "</script>".into();
    let page = viewer::formations_html(
        &[all, formation::parse(ATTACK).unwrap()],
        &cast_all(MOVES).unwrap(),
    );
    assert!(page.contains(r#""3-2-1""#));
    assert!(page.contains(r#""2-4""#));
    assert!(page.contains("ユーゴ（左バックに預ける）"));
    assert!(!page.contains("__FORMATIONS__"));
    assert!(!page.contains("__PARTS"));
    // 動きを計算して棒人形にする wasm（先頭の 4 バイトは「\0asm」）が入っている。
    assert!(!page.contains("__WASM__"));
    assert!(page.contains(r#"id="wasm">AGFzb"#));
    assert_eq!(page.matches("</script>").count(), 3);
}

fn cast_all(text: &str) -> Result<Vec<moves::CastMove>, String> {
    moves::parse(text).and_then(|all| moves::cast_all(&all, &formation::parse(ATTACK).unwrap()))
}

#[test]
fn yugo_is_one_move_shifted_along_the_line() {
    // 端から並べると、預かる人・隣・もらう人は、いつも続きの 3 人になる。
    let line = ["LW", "LB", "CB", "RB", "RW"];
    let at = |who: &str| line.iter().position(|w| *w == who).unwrap().cast_signed();
    let mut keepers = vec![];
    let yugo = |m: &moves::CastMove| m.name.starts_with("ユーゴ");
    for m in cast_all(MOVES).unwrap().into_iter().filter(yugo) {
        let [first, last] = &m.steps[..] else {
            panic!("パスは 2 つ")
        };
        let [next, keeper] = &first.pass;
        let receiver = &last.pass[1];
        // 書かなければ 1 歩。
        assert_eq!([first.carry, last.carry], [1, 3]);
        // 打つのは、最後に受けた人だけ。
        assert_eq!([first.shoot, last.shoot], [false, true]);
        assert_eq!(last.pass[0], *keeper);
        assert_eq!(first.runs[next], *receiver);
        assert_eq!(first.runs[receiver], *next);
        let step = at(next) - at(keeper);
        assert_eq!(step.abs(), 1);
        assert_eq!(at(receiver) - at(next), step);
        keepers.push(keeper.clone());
    }
    assert_eq!(keepers, ["LB", "RB", "LW", "RW"]);
}

#[test]
fn moves_that_cannot_be_played_are_refused() {
    let refused = |from: &str, to: &str| {
        let text = MOVES.replacen(from, to, 1);
        assert_ne!(text, MOVES, "{from} がありません");
        cast_all(&text).unwrap_err()
    };
    assert!(refused("\"3-3\"", "\"4-2\"").contains("攻めにありません"));
    assert!(refused("[\"預かる\", \"もらう\"]", "[\"隣\", \"もらう\"]").contains("持っていません"));
    assert!(refused("\"預かる\": \"LB\"", "\"預かる\": \"CB\"").contains("自分へ"));
    assert!(refused("\"もらう\": \"RB\"", "\"もらう\": \"XX\"").contains("XX が並び"));
    assert!(refused("\"もらう\": \"RB\"", "\"もらう\": \"CB\"").contains("同じ人"));
    assert!(refused("\"もらう\": \"RB\"", "\"もらう\": \"LB\"").contains("受ける人"));
    assert!(refused("\"隣\": \"もらう\", ", "").contains("同じ所"));
    assert!(refused("\"隣\": \"CB\", ", "").contains("役は"));
    assert!(refused("右バックに預ける", "左バックに預ける").contains("2 つあります"));
    assert!(refused("\"carry\": 3", "\"carry\": 4").contains("3 歩まで"));
    let screen = "\"screen\": \"ふさぐ\"";
    assert!(refused(screen, "\"screen\": \"出す\"").contains("役は"));
    assert!(refused("\"ふさぐ\": \"PV\"", "\"ふさぐ\": \"CB\"").contains("加われません"));
    assert!(refused("\"ふさぐ\": \"PV\"", "\"ふさぐ\": \"XX\"").contains("XX が並び"));
    let unshot = format!("{screen}, \"carry\": 3, \"shoot\": true");
    assert!(refused(&unshot, screen).contains("打つパスでだけ"));
    let twice = r#"{"format": 1, "title": "", "moves": [{"name": "2 本", "formation": "3-3", "casts": [
        {"name": "", "who": {"ふさぐ": "PV", "出す": "CB", "打つ": "RB"}}
    ], "steps": [
        {"pass": ["ふさぐ", "出す"]},
        {"pass": ["出す", "打つ"], "screen": "ふさぐ", "carry": 3, "shoot": true}
    ]}]}"#;
    let e = cast_all(twice).unwrap_err();
    assert!(e.contains("加われません"), "{e}");
    let early = "\"runs\": {\"隣\": \"もらう\", \"もらう\": \"隣\"}";
    let e = refused(early, &format!("{early}, \"shoot\": true"));
    assert!(e.contains("最後のパスにだけ"), "{e}");
}
