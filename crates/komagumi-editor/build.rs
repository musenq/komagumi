//! Windows (MSVC) ビルド時に、実行ファイルへアプリアイコン（`dist/icon.ico`）を埋め込む。
//! 画面に出す版の番号も、ここで決める。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// gitに聞く。gitがないときや、配られたソースから作るときは `None`
fn git(args: &[&str]) -> Option<String> {
    let done = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8(done.stdout).ok()?.trim().to_owned())
}

/// 版のタグ（`v0.1.0`）から作れば番号だけ、そうでなければコミットの番号を付ける
fn version() -> String {
    let number = env::var("CARGO_PKG_VERSION").unwrap();
    // ほかのgitリポジトリの中に置かれているときは、そのコミットを出さない
    let commit =
        git(&["ls-files", "--error-unmatch", "build.rs"]).and_then(|_| git(&["rev-parse", "--short=7", "HEAD"]));
    // コミットやタグが変わったら、作り直す
    for name in ["logs/HEAD", "refs/tags", "packed-refs"] {
        if let Some(path) = git(&["rev-parse", "--git-path", name]).filter(|p| Path::new(p).exists()) {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    let tags = git(&["tag", "--points-at", "HEAD"]).unwrap_or_default();
    match commit {
        Some(commit) if !tags.lines().any(|t| t == format!("v{number}")) => format!("{number} ({commit})"),
        _ => number,
    }
}

fn main() {
    println!("cargo:rustc-env=KOMAGUMI_EDITOR_VERSION={}", version());
    let icon = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../dist/icon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    if !icon.exists() {
        return;
    }

    let ico = fs::read(&icon).expect("dist/icon.ico を読み込めませんでした");
    let res = build_win32_res(&ico).expect("dist/icon.ico の形式が正しくありません");
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("komagumi-icon.res");
    fs::write(&out, res).expect("アイコンリソースを書き出せませんでした");
    println!("cargo:rustc-link-arg={}", out.display());
}

fn push_res_entry(out: &mut Vec<u8>, res_type: u16, res_id: u16, data: &[u8]) {
    // 32-bit Win32 .res header (both TYPE and NAME are numeric IDs -> header size = 32 bytes)
    out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // DataSize
    out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
    out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // TYPE ordinal marker
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // NAME ordinal marker
    out.extend_from_slice(&res_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&0x1030u16.to_le_bytes()); // MemoryFlags (MOVEABLE | PURE | DISCARDABLE)
    out.extend_from_slice(&0u16.to_le_bytes()); // LanguageId (LANG_NEUTRAL)
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn build_win32_res(ico: &[u8]) -> Option<Vec<u8>> {
    if ico.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let kind = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || kind != 1 || count == 0 || ico.len() < 6 + count * 16 {
        return None;
    }

    let mut out = Vec::new();
    // Standard 32-byte empty header required at the start of every 32-bit .res file
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    // Build RT_GROUP_ICON payload + emit each RT_ICON entry
    let mut group = Vec::with_capacity(6 + count * 14);
    group.extend_from_slice(&ico[..6]);
    for i in 0..count {
        let entry = &ico[6 + i * 16..6 + (i + 1) * 16];
        let size = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        let payload = ico.get(offset..offset.checked_add(size)?)?;
        let id = u16::try_from(i + 1).ok()?;
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
        push_res_entry(&mut out, 3 /* RT_ICON */, id, payload);
    }
    push_res_entry(&mut out, 14 /* RT_GROUP_ICON */, 1, &group);
    Some(out)
}
