# AGENTS.md

ハンドボールの場面とプレーを、競技規則で裁けて、動かして見られるようにするためのリポ。
場面を JSON で渡すと判定が JSON で返るコマンド `hb4` と、プレー・並びのデータ、それを棒人形で再生するページを持つ。

## 使いたい人を案内する

主な利用者はハンドボールの選手・指導者・審判・ファンで、コマンドや JSON に慣れているとは限らない。やりたいことを聞き、JSON を書く・コマンドを打つ・結果を言葉に戻すのはエージェントが引き受ける。

- **場面の判定を聞かれたら**、skill `judge-scene`（`.agents/skills/judge-scene/SKILL.md`）に従う。記憶にある規則で答えない
- **プレーを見たいと言われたら**、HTML を一時ファイルに出して、ブラウザで開く。書き方は [docs/play.md](docs/play.md)
  - `cargo run -q -- play plays/jump-shot.json > <一時ファイル>.html`（`plays/` に、跳んで打つ・床から打つ・2 人のパスからシュート・フェイントで抜いて打つ（インとアウト）がある）
  - 同じプレーを裁くのは `cargo run -q -- judge-play plays/jump-shot.json`（docs/play.md の「場面を取り出して裁く」）
- **並びや攻めの動きを見たいと言われたら**、同じく HTML を出して開く。書き方は [docs/formation.md](docs/formation.md)
  - `cargo run -q -- formation formations/defense.json formations/attack.json formations/moves.json > <一時ファイル>.html`
  - ブラウザを開かずに、同じ動きを JSON で出して裁くのは `hb4 dots`（docs/formation.md の「点の動きをコマンドで出す」）
- コマンドの一覧は `cargo run -q`（引数なし）で出る。最初の 1 回は、ビルドに数分かかると伝える
- Rust が無ければ https://www.rust-lang.org/ja/tools/install から入れてもらう。版は `rust-toolchain.toml` が決める。Nix を使う人は、コマンドの前に `nix develop -c` を付けても同じ（`flake.nix` は Apple Silicon の Mac 用）

## うまくいかないとき

判定が競技規則と違う・場面を書き表せない・コマンドが思わぬ所で止まる、などは、Issues に上がらないと直す側に見えない。
その場で https://github.com/kinjo-ryura/handball4agents/issues への起票を勧める。
Issues は誰でも読めるので、手元のパスなど利用者を特定できるものは入れない。

## 直すとき

**モデル化では、何がその動きを生んでいるかを取り出す。**
大きく効くものから 1 つずつ。らしく見えない所は、見た目に合わせて数字をいじらず、取り出せていないものか、取り違えているものを探す。

- `main` へは直接 push できない。変更はブランチを切って PR で出し、CI の `check` が緑になってから入る
- 確かめ: `cargo fmt --check`・`cargo clippy --all-targets -- -D warnings`・`cargo test`（CI の `check` と同じ）
- 条文を足したら [docs/coverage.md](docs/coverage.md) も、出来事・状態・問いを足したら [docs/scene.md](docs/scene.md) も直す
- **競技規則の条文と、問題集の文を写さない。** 書くのは、条番号と自分の言葉の要約だけ
- 数字を足すときは、測った値か仮の値かを書類に書く
- skill は Codex（`.agents/skills`）と Claude Code（`.claude/skills`）で置き場が違うので、同じものを 2 か所に置く（`tests/skills.rs` が比べる）
