//! 点の動きの計算と、棒人形のページにする所を wasm にして、並びの図のページに埋め込めるようにする。

use std::path::Path;
use std::process::Command;
use std::{env, fs};

fn main() {
    for path in [
        "build.rs",
        "Cargo.toml",
        "Cargo.lock",
        "src",
        "formations",
        "viewer/index.html",
        "viewer/parts.css",
        "viewer/parts.js",
    ] {
        println!("cargo::rerun-if-changed={path}");
    }
    // wasm を作るために、もう一度ここが動く。
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        return;
    }
    let out = env::var("OUT_DIR").expect("OUT_DIR は cargo が渡す");
    let page = Path::new(&out).join("page.wasm");
    // clippy は中身を使わないので、作らずに済ませる。
    if cfg!(clippy) {
        fs::write(page, []).expect("空の wasm を書けません");
        return;
    }
    let target = Path::new(&out).join("wasm");
    let home = env::var("HOME").expect("HOME が無い");
    let status = Command::new(env::var("CARGO").expect("CARGO は cargo が渡す"))
        .args(["rustc", "--quiet", "--locked", "--release", "--lib"])
        .args(["--crate-type", "cdylib"])
        .args(["--target", "wasm32-unknown-unknown", "--target-dir"])
        .arg(&target)
        .env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s")
        .env("CARGO_PROFILE_RELEASE_LTO", "true")
        .env("CARGO_PROFILE_RELEASE_PANIC", "abort")
        .env("CARGO_PROFILE_RELEASE_STRIP", "true")
        // 外側の cargo を包む道具の設定を引き継がない。
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        // 失敗の理由に入るソースの場所から、作った人のフォルダの名前を消す。wasm はサイトで配る。
        .env(
            "CARGO_ENCODED_RUSTFLAGS",
            format!("--remap-path-prefix={home}="),
        )
        .status()
        .expect("cargo を動かせません");
    assert!(status.success(), "wasm を作れません");
    let built = target.join("wasm32-unknown-unknown/release/handball4agents.wasm");
    let wasm = fs::read(built).expect("wasm を読めません");
    let named = wasm.windows(home.len()).any(|w| w == home.as_bytes());
    assert!(!named, "wasm に、作った人のフォルダの名前が残っています");
    fs::write(page, wasm).expect("wasm を写せません");
}
