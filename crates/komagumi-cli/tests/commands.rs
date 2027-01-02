//! コマンドを実際に動かし、AIが読むJSONと終了コードを確かめる。

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

struct Work(PathBuf);

impl Work {
    fn new(name: &str) -> Self {
        let work = Self(std::env::temp_dir().join(format!("komagumi-cli-{name}-{}", std::process::id())));
        assert!(work.run(&["new", work.0.to_str().unwrap()]).status.success());
        work
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_in("ja", args)
    }

    fn run_in(&self, language: &str, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_komagumi"));
        command.env("KOMAGUMI_LANG", language).arg("-p").arg(&self.0).args(args).output().unwrap()
    }

    /// 終了コードを確かめ、標準出力のJSONを返す
    fn json(&self, ok: bool, args: &[&str]) -> Value {
        let out = self.run(args);
        assert_eq!(out.status.success(), ok, "{}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn page(&self) -> PathBuf {
        self.0.join("pages/001.toml")
    }

    fn apply(&self, ok: bool, version: &Value, edits: Value) -> Value {
        let file = self.0.join("edits.json");
        std::fs::write(&file, json!({ "version": version, "edits": edits }).to_string()).unwrap();
        self.json(ok, &["apply", "1", file.to_str().unwrap(), "--json"])
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// 原稿の一部を書き換える
fn replace(path: &Path, from: &str, to: &str) -> String {
    let before = read(path);
    assert!(before.contains(from), "{before}");
    let after = before.replace(from, to);
    std::fs::write(path, &after).unwrap();
    after
}

#[test]
fn a_problem_can_be_fixed_with_the_json_alone() {
    let work = Work::new("fix");
    replace(&work.page(), "at = [0.75, 0.40]", "at = [1.06, 0.40]");

    let found = work.json(false, &["check", "--json"]);
    assert_eq!(found["errors"], 1, "{found:#}");
    let page = &found["pages"][0];
    let problem = &page["diagnostics"][0];
    assert_eq!((&problem["rule"], &problem["target"]), (&json!("out-of-page"), &json!("p1/b1")));

    work.apply(true, &page["version"], json!([problem["fixes"][0]]));
    let found = work.json(true, &["check", "--json"]);
    assert_eq!((&found["errors"], &found["warnings"]), (&json!(0), &json!(0)), "{found:#}");
    // コメントは残っている
    assert!(read(&work.page()).contains("# image = \"assets/cut01.png\""));
}

#[test]
fn a_stale_version_is_refused_with_the_current_page() {
    let work = Work::new("stale");
    let old = work.json(true, &["show", "1", "--json"])["version"].clone();
    let edited = replace(&work.page(), "書きます。", "直しました。");

    let result = work.apply(false, &old, json!([{ "op": "set", "target": "b1", "at": [0.5, 0.5] }]));
    assert_eq!(result["error"]["kind"], "stale-version");
    assert_eq!(result["current"]["balloons"][0]["lines"][2], "直しました。");
    assert_eq!(read(&work.page()), edited);
}

#[test]
fn a_failed_edit_changes_nothing() {
    let work = Work::new("atomic");
    let before = read(&work.page());
    let version = work.json(true, &["show", "1", "--json"])["version"].clone();
    let good = json!({ "op": "set", "target": "b1", "at": [0.5, 0.5] });
    for bad in [
        json!({ "op": "set", "target": "b9", "at": [0.5, 0.5] }),
        json!({ "op": "set", "target": "b1", "colour": "red" }),
        json!({ "op": "remove", "target": "p1" }),
    ] {
        let result = work.apply(false, &version, json!([good, bad]));
        assert_eq!(result["error"]["kind"], "invalid-edit", "{result:#}");
        assert_eq!(read(&work.page()), before);
    }
    let files = std::fs::read_dir(work.0.join("pages")).unwrap().count();
    assert_eq!(files, 1, "一時ファイルが残っている");
}

#[test]
fn a_dry_run_changes_nothing() {
    let work = Work::new("dry");
    let before = read(&work.page());
    let version = work.json(true, &["show", "1", "--json"])["version"].clone();
    let file = work.0.join("edits.json");
    let edits = json!([{ "op": "set", "target": "b1", "at": [0.5, 0.5] }]);
    std::fs::write(&file, json!({ "version": version, "edits": edits }).to_string()).unwrap();
    let view = work.json(true, &["apply", "1", file.to_str().unwrap(), "--json", "--dry-run"]);
    assert_eq!(view["balloons"][0]["at"], json!([0.5, 0.5]));
    assert_eq!(read(&work.page()), before);
}

#[test]
fn unreadable_pages_are_reported_with_the_others() {
    let work = Work::new("syntax");
    std::fs::write(work.0.join("pages/002.toml"), "schema = 1\nなに\n").unwrap();
    let found = work.json(false, &["check", "--json"]);
    assert_eq!(found["pages"].as_array().unwrap().len(), 2);
    assert_eq!(found["pages"][1]["diagnostics"][0]["rule"], "invalid-manuscript");
}

#[test]
fn writing_out_records_the_fonts() {
    let work = Work::new("export");
    assert!(work.run(&["render"]).status.success());
    assert!(read(&work.0.join("fonts.lock")).contains("antique = "));
    assert!(work.run(&["export"]).status.success());
    assert!(std::fs::read(work.0.join("out/book.pdf")).unwrap().starts_with(b"%PDF-"));

    // 画像が欠けたら、書き出しても失敗として終わる
    replace(&work.page(), "# image", "image");
    for command in ["render", "export", "check"] {
        assert!(!work.run(&[command]).status.success(), "{command}");
    }
}

#[test]
fn an_electronic_book_is_written() {
    let work = Work::new("epub");
    let magic = |path: &str| std::fs::read(work.0.join(path)).unwrap()[30..58].to_vec();
    let out = work.run(&["export", "--format", "epub", "--height", "600"]);
    assert!(out.status.success() && String::from_utf8_lossy(&out.stderr).contains("authors = "), "{out:?}");
    assert_eq!(magic("out/book.epub"), b"mimetypeapplication/epub+zip");
    // 拡張子でも選べる
    let file = work.0.join("a.epub");
    assert!(work.run(&["export", "-o", file.to_str().unwrap(), "--height", "600"]).status.success());
    assert_eq!(magic("a.epub"), b"mimetypeapplication/epub+zip");
    for (args, hint) in [
        (&["--format", "epub", "--bleed"][..], "印刷用"),
        (&["--height", "600"], "EPUB"),
        (&["--format", "epub", "--height", "5"], "600〜"),
    ] {
        let out = work.run(&[&["export"], args].concat());
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains(hint), "{out:?}");
    }
}

#[test]
fn printing_warns_about_rough_line_art() {
    let work = Work::new("print");
    let art = Path::new(env!("CARGO_MANIFEST_DIR")).join("../komagumi-render/tests/sample/assets/cut01.png");
    std::fs::copy(art, work.0.join("assets/cut01.png")).unwrap();
    replace(&work.page(), "# image", "image");
    for (args, printing) in [
        (&["render"][..], false),
        (&["export"], false),
        (&["render", "--bleed"], true),
        (&["render", "--dpi", "350"], true),
        (&["export", "--bleed"], true),
        (&["check"], false),
        (&["check", "--print"], true),
    ] {
        let out = work.run(args);
        // 注意だけなので、書き出しは成功する
        assert!(out.status.success(), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr).contains("印刷時に"), printing, "{args:?}");
    }
}

#[test]
fn the_art_list_can_be_handed_to_an_artist() {
    let work = Work::new("art");
    replace(&work.page(), "id = \"p1\"\n", "id = \"p1\"\nart = \"屋上。\\n笑う顔\"\n");
    let list = work.json(true, &["art", "--json"]);
    let [w, h] = [0, 1].map(|i| list["arts"][0]["pixels"]["color_350dpi"][i].as_u64().unwrap());
    let out = work.run(&["art"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success() && text.starts_with("# 必要な絵の一覧"), "{text}");
    assert!(text.contains("1ページ p1：絵待ち") && text.contains("屋上。 笑う顔"), "{text}");
    assert!(text.contains(&format!("最低限の大きさ：カラー {w}×{h}px（350dpi）")), "{text}");
    let [w, h] = [0, 1].map(|i| list["arts"][0]["pixels"]["color_suggested"][i].as_u64().unwrap());
    assert!(text.contains(&format!("おすすめの大きさ：カラー {w}×{h}px")) && text.contains("5%"), "{text}");
    let file = work.0.join("out/art.md");
    assert!(work.run(&["art", "1", "-o", file.to_str().unwrap()]).status.success());
    assert_eq!(read(&file), text);
    let english = String::from_utf8(work.run_in("en", &["art"]).stdout).unwrap();
    assert!(english.starts_with("# Artwork list") && english.contains("Awaiting art"), "{english}");
    assert!(english.contains("Suggested size:") && english.contains("fingertips"), "{english}");

    // 合わない絵は、そろっていても、今の大きさと直し方が分かる
    let fitting = read(&work.page());
    let wide = image::RgbImage::from_fn(2400, 1200, |x, _| image::Rgb([200, (x % 200) as u8, 40]));
    wide.save(work.0.join("assets/wide.png")).unwrap();
    let narrow = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\", \"p2\"] }, { height = 1, panels = [\"p3\"] }]\n\
                  [[panel]]\nid = \"p1\"\nimage = \"assets/wide.png\"\n[[panel]]\nid = \"p2\"\n[[panel]]\nid = \"p3\"\n";
    std::fs::write(work.page(), narrow).unwrap();
    let text = String::from_utf8(work.run(&["art"]).stdout).unwrap();
    let ready = text.split("## そろっている絵").nth(1).unwrap();
    for part in ["2400×1200px、横:縦 = 2.00:1", "今の絵で見えている範囲", "350dpiに足りません", "focus"]
    {
        assert!(ready.contains(part), "{part}: {text}");
    }
    assert!(text.contains("確かめたほうがよい絵："), "{text}");
    std::fs::write(work.page(), fitting).unwrap();

    // 絵待ちがあっても書き出せ、確認用のものは仕上がりと別のファイルになる
    let done = work.run(&["export"]);
    assert!(done.status.success() && String::from_utf8_lossy(&done.stderr).contains("1ページ p1 [awaiting-art]"));
    assert!(work.run(&["export", "--storyboard"]).status.success());
    assert!(!work.run(&["export", "--storyboard", "--for", "kdp"]).status.success());
    assert!(work.run(&["render", "--art"]).status.success() && work.run(&["overview", "--art"]).status.success());
    for name in ["book.pdf", "storyboard.pdf", "001-art.png", "overview-art.png"] {
        assert!(work.0.join("out").join(name).exists(), "{name}");
    }
    assert!(!work.0.join("out/001.png").exists() && !work.0.join("out/overview.png").exists());
}

#[test]
fn files_for_printers_follow_their_rules() {
    let work = Work::new("press");
    let bytes = |path: &str| std::fs::read(work.0.join(path)).unwrap();
    // 隠しノンブルにすると、ふだんの絵には出ない
    assert!(work.run(&["render"]).status.success());
    let plain = bytes("out/001.png");
    let book = work.0.join("komagumi.toml");
    let hidden = "page_number = { start = 3, position = \"hidden\" }";
    replace(&book, "[page]\n", &format!("[page]\n{hidden}\n"));
    assert!(work.run(&["render"]).status.success());
    assert_eq!(bytes("out/001.png"), plain);

    // 印刷所に出すものは、別のフォルダに、ノンブルと同じ番号で入る
    let header = |path: &str| {
        let data = bytes(path);
        let word = |at: usize| u16::from_be_bytes([data[at], data[at + 1]]);
        let long = |at: usize| u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
        // 幅、高さ、1色のビット数、色の種類
        (long(18), long(14), word(22), word(24))
    };
    assert!(work.run(&["export", "--for", "print-mono"]).status.success());
    assert!(!work.0.join("out/print-mono/001.psd").exists());
    // 188×263mmの、600dpi
    assert_eq!(header("out/print-mono/003.psd"), (4441, 6213, 8, 1));
    assert!(work.run(&["export", "--for", "print-color"]).status.success());
    assert_eq!(header("out/print-color/003.psd"), (2591, 3624, 8, 3));
    let bw = ["export", "--format", "psd-flat", "--color", "bw", "--hidden-numbers", "--marks", "--dpi", "100"];
    assert!(work.run(&bw).status.success());
    // トンボのぶん、四方に12mmずつ広がる
    assert_eq!(header("out/print/003.psd"), (835, 1130, 1, 0));
    assert_eq!(bytes("out/001.png"), plain);

    let out = work.run(&["export", "--for", "kdp"]);
    assert!(out.status.success() && String::from_utf8_lossy(&out.stderr).contains("24ページ以上"), "{out:?}");
    assert!(bytes("out/kdp/book.pdf").starts_with(b"%PDF-"));

    for (args, hint) in [
        (&["--for", "kdp", "--marks"][..], "--for"),
        (&["--format", "jpeg", "--color", "bw"], "psd-flat"),
        (&["--color", "gray"], "png"),
        (&["--format", "psd", "--color", "gray"], "psd-flat"),
        (&["--format", "epub", "--marks"], "印刷用"),
        (&["--format", "png", "-o", "a.png"], "--output"),
        (&["--dpi", "300"], "画像"),
    ] {
        let out = work.run(&[&["export"], args].concat());
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains(hint), "{args:?}: {out:?}");
    }
}

#[test]
fn layered_files_are_written_for_finishing() {
    let work = Work::new("psd");
    // 幅は、182mmを350dpiで描いた大きさ。拡張子でも選べる
    let out = work.run(&["render", "--format", "psd"]);
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("2508×"), "{out:?}");
    let file = work.0.join("layers.psd");
    assert!(work.run(&["render", "1", "-o", file.to_str().unwrap(), "--dpi", "72"]).status.success());
    for path in [work.0.join("out/001.psd"), file] {
        assert!(std::fs::read(path).unwrap().starts_with(b"8BPS"));
    }
}

#[test]
fn pages_can_be_seen_side_by_side() {
    let work = Work::new("overview");
    assert!(work.run(&["add"]).status.success() && work.run(&["overview"]).status.success());
    assert!(work.0.join("out/overview.png").exists() && !work.0.join("fonts.lock").exists());
    // 絵が欠けたら、失敗として終わる
    replace(&work.page(), "# image", "image");
    let out = work.run(&["overview"]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("image-unreadable"));
    assert!(work.run(&["overview", "2"]).status.success());
    assert!(work.run(&["overview", "2", "--first-side", "right"]).status.success());
}

#[test]
fn edits_can_be_undone_and_redone() {
    let work = Work::new("undo");
    assert!(!work.run(&["undo"]).status.success() && !work.run(&["redo"]).status.success());
    // 直接書き換えたものも、書き出すたびに残る
    let first = read(&work.page());
    assert!(work.run(&["render"]).status.success());
    let second = replace(&work.page(), "書きます。", "直しました。");
    assert!(work.run(&["render"]).status.success());
    let version = work.json(true, &["show", "1", "--json"])["version"].clone();
    work.apply(true, &version, json!([{ "op": "set", "target": "b1", "at": [0.5, 0.5] }]));
    let third = read(&work.page());

    for expected in [&second, &first] {
        assert!(work.run(&["undo"]).status.success());
        assert_eq!(&read(&work.page()), expected);
    }
    assert!(!work.run(&["undo"]).status.success());
    for expected in [&second, &third] {
        assert!(work.run(&["redo", "1"]).status.success());
        assert_eq!(&read(&work.page()), expected);
    }
    let history = work.json(true, &["history", "1", "--json"]);
    let oldest = history.as_array().unwrap().last().unwrap()["version"].as_str().unwrap().to_string();
    assert!(work.run(&["undo", "1", "--to", &oldest]).status.success());
    assert_eq!(read(&work.page()), first);
    // Gitの記録には入らない
    assert_eq!(read(&work.0.join(".komagumi/.gitignore")), "*\n");
}

#[test]
fn words_are_found_and_replaced_from_the_command_line() {
    let w = Work::new("lines");
    let out = |args: &[&str]| String::from_utf8(w.run(args).stdout).unwrap();
    assert!(out(&["lines"]).contains("p1/b1 ここに／セリフを／書きます。"));
    assert!(out(&["lines", "--find", "ないことば"]).contains("セリフ0個"));
    let before = read(&w.page());
    assert!(out(&["replace", "セリフ", "言葉", "--dry-run"]).contains("原稿は変更していません"));
    assert_eq!(read(&w.page()), before);
    assert!(out(&["replace", "セリフ", "言葉"]).contains("komagumi undo 1"));
    assert!(read(&w.page()).contains("言葉を"));
    out(&["undo", "1"]);
    assert_eq!(read(&w.page()), before);
    assert!(!w.run(&["replace", "", "あ"]).status.success());
}

#[test]
fn a_finished_page_is_locked_and_unlocked() {
    let work = Work::new("protect");
    let before = read(&work.page());
    assert!(work.run(&["protect", "1"]).status.success());
    let out = work.run(&["remove", "1"]);
    assert!(!out.status.success());
    let reason = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(reason.contains("komagumi protect 1 --off"), "{reason}");
    let out = work.run(&["replace", "セリフ", "文"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("編集ロック中"));
    // 検査と書き出しは、いつもどおりできる
    work.json(true, &["check", "--json"]);
    assert!(work.run(&["render"]).status.success());
    assert!(work.run(&["protect", "1", "--off"]).status.success());
    assert_eq!(read(&work.page()), before);
    assert!(!work.run(&["protect", "9"]).status.success());
}

#[test]
fn a_panel_can_be_drawn_alone_with_ids() {
    let work = Work::new("panel");
    assert!(work.run(&["render", "1", "--panel", "p2", "--ids"]).status.success());
    // 仕上がりの画像とは別の名前になり、IDの書体は記録されない
    assert!(work.0.join("out/001-p2-ids.png").exists() && !work.0.join("out/001.png").exists());
    assert!(!read(&work.0.join("fonts.lock")).contains("gothic"));
    let out = work.run(&["render", "1", "--panel", "p9"]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("p1, p2, p3"));
}

#[test]
fn pages_can_be_written_as_other_images() {
    let work = Work::new("formats");
    let size = |name: &str| image_size(&work.0.join("out").join(name));
    let ok = |args: &[&str]| assert!(work.run(args).status.success(), "{args:?}");
    ok(&["render", "--dpi", "50"]);
    ok(&["render", "--dpi", "50", "--format", "jpeg"]);
    ok(&["render", "--dpi", "50", "--format", "webp", "--grid", "--ids"]);
    // 拡張子から形式を決める
    ok(&["render", "1", "--dpi", "50", "-o", work.0.join("out/a.webp").to_str().unwrap()]);
    let png = size("001.png");
    assert_eq!([size("001.jpg"), size("001-ids-grid.webp"), size("a.webp")], [png; 3]);
}

/// 中身から形式を見分け、寸法を読む。拡張子と中身が違えば失敗する
fn image_size(path: &Path) -> [u32; 2] {
    let data = std::fs::read(path).unwrap();
    let be = |i: usize| u32::from_be_bytes(data[i..i + 4].try_into().unwrap());
    match path.extension().unwrap().to_str().unwrap() {
        "png" => [be(16), be(20)],
        "webp" => {
            // 劣化なしの寸法は、14ビットずつ、1を引いて入っている
            assert_eq!(&data[12..16], b"VP8L");
            let bits = u32::from_le_bytes(data[21..25].try_into().unwrap());
            [(bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1]
        }
        _ => {
            let at = data.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
            let read = |i: usize| u32::from(u16::from_be_bytes([data[at + i], data[at + i + 1]]));
            [read(7), read(5)]
        }
    }
}

#[test]
fn pages_and_the_book_can_be_edited() {
    let work = Work::new("book");
    assert!(work.run(&["add"]).status.success() && work.run(&["add", "7"]).status.success());
    assert!(!work.run(&["add", "2"]).status.success());
    let book = work.json(true, &["show", "book", "--json"]);
    assert_eq!(book["all_pages"], json!([1, 2, 7]));

    let file = work.0.join("edits.json");
    let edits = json!([{ "op": "set", "target": "page", "size": [128, 182] }]);
    std::fs::write(&file, json!({ "version": book["version"], "edits": edits }).to_string()).unwrap();
    let args = ["apply", "book", file.to_str().unwrap(), "--json"];
    work.json(true, &args);
    assert_eq!(work.json(true, &["show", "7", "--json"])["size"], json!([128.0, 182.0]));
    assert_eq!(work.json(false, &args)["error"]["kind"], "stale-version");
}

#[test]
fn pages_can_be_moved_and_removed() {
    let work = Work::new("pages");
    let said = |args: &[&str]| {
        let out = work.run(args);
        assert!(out.status.success(), "{args:?} {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let text = |n: u32| read(&work.0.join(format!("pages/{n:03}.toml")));
    let first = text(1);
    said(&["add"]);
    said(&["add"]);
    replace(&work.0.join("pages/003.toml"), "書きます。", "三です。");
    let moved = said(&["move", "3", "1"]);
    assert!(moved.contains("1ページ → 2ページ") && moved.contains("書き出し直して"), "{moved}");
    assert!(text(1).contains("三です。") && text(2) == first);

    assert!(said(&["remove", "1", "2"]).contains("全1ページ"));
    assert!(!work.0.join("pages/002.toml").exists());
    // 何も付けない undo は、最後にしたことから戻す
    assert!(said(&["undo"]).contains("1、2ページを削除"));
    assert!(text(1).contains("三です。"));
    said(&["undo"]);
    assert!(text(3).contains("三です。"));
    assert!(said(&["redo", "pages"]).contains("3ページを1ページの位置へ移動"));
    assert!(text(1).contains("三です。"));
    assert!(said(&["history", "pages"]).contains("ページ構成"));

    for args in [&["remove"][..], &["remove", "9"], &["move", "1", "9"], &["show", "pages"]] {
        assert!(!work.run(args).status.success(), "{args:?}");
    }
    // 間に入れたいときの方法を伝える
    let out = work.run(&["add", "2"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("komagumi move"));
}

#[test]
fn missing_things_say_what_to_do_next() {
    let work = Work::new("missing");
    let message = |args: &[&str]| {
        let out = work.run(args);
        assert!(!out.status.success(), "{args:?}");
        String::from_utf8(out.stderr).unwrap()
    };
    for args in [&["render", "9"][..], &["check", "9"], &["show", "9"]] {
        let said = message(args);
        assert!(
            said.contains("009.toml") && said.contains("既存のページ: 1）") && said.contains("komagumi add"),
            "{said}"
        );
    }
    std::fs::write(work.page(), [0x83, 0x7d]).unwrap();
    assert!(message(&["check"]).contains("UTF-8で保存し直してください"));
    std::fs::remove_file(work.0.join("komagumi.toml")).unwrap();
    let said = message(&["render"]);
    assert!(said.contains("-p") && said.contains("komagumi new"), "{said}");
    assert!(!said.contains("Caused by"), "{said}");
}

/// 説明書の「最初の1ページを作る」を、書いてあるとおりに進める
#[test]
fn the_manual_makes_a_page() {
    follow("manual.md", "ja");
    follow("manual.en.md", "en");
}

fn follow(manual: &str, language: &str) {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manual = read(&repository.join("docs").join(manual)).replace("\r\n", "\n");
    let blocks: Vec<&str> = manual.split("```toml\n").skip(1).map(|rest| rest.split("```").next().unwrap()).collect();
    let version = String::from_utf8(Work::new(&format!("version-{language}")).run(&["--version"]).stdout).unwrap();
    assert!(manual.contains(&format!("`{}`", version.trim())), "説明書の版の表示と違う: {version}");
    let [panels, balloons, fixed] = blocks[..] else { panic!("手順のTOMLは3つのはず: {}", blocks.len()) };

    let work = Work(std::env::temp_dir().join(format!("komagumi-cli-manual-{language}-{}", std::process::id())));
    assert!(work.run_in(language, &["new", work.0.to_str().unwrap(), "--language", language]).status.success());
    for n in 1..=6 {
        let name = format!("assets/cut{n:02}.png");
        std::fs::copy(repository.join("examples/sample").join(&name), work.0.join(&name)).unwrap();
    }
    let check = |source: &str| {
        std::fs::write(work.page(), source).unwrap();
        let out = work.run_in(language, &["check"]);
        assert!(out.status.success());
        String::from_utf8(out.stderr).unwrap()
    };
    assert_eq!(check(panels), "");
    let page = format!("{panels}\n{balloons}");
    let warning = check(&page);
    assert!(warning.contains("covers-keepout") && manual.contains(warning.trim_end()), "{warning}");
    // 「b2 の at を書き換える」
    let (before, b2) = page.split_once("id = \"b2\"").unwrap();
    let at = b2.lines().find(|line| line.starts_with("at = ")).unwrap();
    assert_eq!(check(&format!("{before}id = \"b2\"{}", b2.replacen(&format!("{at}\n"), fixed, 1))), "");
}

#[test]
fn an_english_comic_starts_with_english_settings() {
    let work = Work(std::env::temp_dir().join(format!("komagumi-cli-english-{}", std::process::id())));
    assert!(work.run(&["new", work.0.to_str().unwrap(), "--language", "en"]).status.success());
    let checked = work.run(&["check"]);
    assert!(checked.status.success() && String::from_utf8_lossy(&checked.stdout).contains("エラー0件、警告0件"));
    // 足したページも英語になり、`**` と改行をまたいで言葉を替えられる
    assert!(work.run(&["add"]).status.success());
    assert!(read(&work.0.join("pages/002.toml")).contains("Write your dialogue here."));
    replace(&work.page(), "Write your dialogue here.", "I **never** said\\nthat!");
    assert!(work.run(&["replace", "never said", "only said"]).status.success());
    let page = read(&work.page());
    assert!(page.contains("I only said") && !page.contains("**"), "{page}");
    assert!(!work.run(&["new", "x", "--language", "fr"]).status.success());
}

#[test]
fn an_english_edition_is_made_from_the_same_pages() {
    let work = Work::new("edition");
    let book = std::fs::read(work.0.join("komagumi.toml")).unwrap();
    let lines = work.json(true, &["--edition", "en", "lines", "--json"]);
    let first = &lines[0]["lines"][0];
    assert_eq!(first["text"], "", "{lines:#}");
    assert!(first["original"].as_str().is_some_and(|t| !t.is_empty()), "{lines:#}");

    let id = first["target"].as_str().unwrap();
    let found = work.json(true, &["--edition", "en", "check", "--json"]);
    let rules = found["pages"][0]["diagnostics"].as_array().unwrap();
    assert!(rules.iter().any(|d| d["rule"] == "untranslated"), "{found:#}");
    let before = read(&work.page());
    let file = work.0.join("edits.json");
    let edits = json!([{ "op": "set", "target": id, "text": "Made it in time!" }]);
    std::fs::write(&file, json!({ "version": found["pages"][0]["version"], "edits": edits }).to_string()).unwrap();
    work.json(true, &["--edition", "en", "apply", "1", file.to_str().unwrap(), "--json"]);
    let after = read(&work.page());
    assert!(after.contains("en = { text = \"Made it in time!\" }"), "{after}");
    assert_eq!(after.replace("en = { text = \"Made it in time!\" }\n", "").trim_end(), before.trim_end());

    // 英語版の絵は別のフォルダに出し、日本語版の絵を置き換えない
    assert!(work.run(&["render"]).status.success());
    let japanese = std::fs::read(work.0.join("out/001.png")).unwrap();
    assert!(work.run(&["--edition", "en", "render"]).status.success());
    assert_eq!(std::fs::read(work.0.join("out/001.png")).unwrap(), japanese);
    assert_ne!(std::fs::read(work.0.join("out/en/001.png")).unwrap(), japanese);
    assert_eq!(std::fs::read(work.0.join("komagumi.toml")).unwrap(), book);

    // 両方の版で使うものは、英語版としては変えない
    let edits = json!([{ "op": "set", "target": "p1", "zoom": 2 }]);
    let version = work.json(true, &["show", "1", "--json"])["version"].clone();
    std::fs::write(&file, json!({ "version": version, "edits": edits }).to_string()).unwrap();
    let refused = work.run(&["--edition", "en", "apply", "1", file.to_str().unwrap()]);
    let why = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(!refused.status.success() && why.contains("日本語版と共通"), "{why}");
    assert_eq!(read(&work.page()), after);
}
