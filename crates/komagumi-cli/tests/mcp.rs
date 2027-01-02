//! `komagumi mcp` を実際に動かし、AIと同じように標準入出力でやり取りする。

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

struct Client {
    root: PathBuf,
    server: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    id: u64,
}

impl Client {
    /// 空の作品フォルダでサーバーを始める
    fn new(name: &str) -> Self {
        Self::speaking(name, "ja")
    }

    /// 説明と答えの言葉を選んで始める
    fn speaking(name: &str, language: &str) -> Self {
        let root = std::env::temp_dir().join(format!("komagumi-mcp-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut server = Command::new(env!("CARGO_BIN_EXE_komagumi"))
            .arg("-p")
            .arg(&root)
            .arg("mcp")
            .env("KOMAGUMI_LANG", language)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (input, output) = (server.stdin.take(), BufReader::new(server.stdout.take().unwrap()));
        let mut client = Self { root, server, input, output, id: 0 };
        let hello = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" }
            }),
        );
        assert_eq!(hello["result"]["serverInfo"]["name"], "komagumi", "{hello}");
        assert!(hello["result"]["instructions"].as_str().unwrap().contains("get_format"));
        client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        client
    }

    /// ひな形の1ページがある状態で始める
    fn with_project(name: &str) -> Self {
        let mut client = Self::new(name);
        client.ok("create_project", json!({}));
        client
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.input.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params }));
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        // 標準出力に、通信以外のものが混ざっていないことも確かめる
        let answer: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(answer["id"], self.id, "{answer}");
        answer
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({ "name": tool, "arguments": arguments }))["result"].take()
    }

    /// 成功するはずの呼び出しをして、返ったJSONを読む
    fn ok(&mut self, tool: &str, arguments: Value) -> Value {
        let result = self.call(tool, arguments);
        assert_ne!(result["isError"], true, "{result}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    /// 失敗するはずの呼び出しをして、AIが読む説明を返す
    fn fails(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.call(tool, arguments);
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().into()
    }

    fn page(&self) -> PathBuf {
        self.root.join("pages/001.toml")
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // 入力を閉じたら、自分で終わる
        self.input = None;
        let status = self.server.wait();
        let _ = std::fs::remove_dir_all(&self.root);
        if !std::thread::panicking() {
            assert!(status.unwrap().success());
        }
    }
}

/// JPEGの寸法。SOFの印を探して読む
fn jpeg_size(result: &Value) -> (u32, u32) {
    use base64::Engine;
    let image = &result["content"][1];
    assert_eq!(
        (&image["type"], &image["mimeType"]),
        (&json!("image"), &json!("image/jpeg")),
        "{}",
        result["content"][0]
    );
    let data = base64::engine::general_purpose::STANDARD.decode(image["data"].as_str().unwrap()).unwrap();
    assert_eq!(data[..2], [0xFF, 0xD8]);
    let mut i = 2;
    loop {
        let length = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
        if matches!(data[i + 1], 0xC0..=0xC2) {
            let at = |j: usize| u32::from(u16::from_be_bytes([data[i + j], data[i + j + 1]]));
            return (at(7), at(5));
        }
        i += 2 + length;
    }
}

#[test]
fn tools_are_described() {
    let mut c = Client::new("list");
    let list = c.request("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let mut names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    let expected = [
        "apply_book_edits",
        "apply_edits",
        "check",
        "create_page",
        "create_project",
        "export",
        "get_art_list",
        "get_book",
        "get_format",
        "get_history",
        "get_layouts",
        "get_lines",
        "get_page",
        "move_page",
        "remove_page",
        "render_overview",
        "render_page",
        "replace_page",
        "replace_text",
        "undo",
    ];
    assert_eq!(names, expected);
    for t in tools {
        assert!(!t["description"].as_str().unwrap().is_empty());
        assert_eq!(t["inputSchema"]["type"], "object", "{t}");
        let writes = ["apply_", "create_", "export", "move_", "remove_", "replace_", "undo"];
        let writes = writes.iter().any(|w| t["name"].as_str().unwrap().starts_with(w));
        assert_eq!(t["annotations"]["readOnlyHint"], !writes, "{t}");
    }
    // 編集命令の4つの形が、引数の説明に入っている
    let apply = tools.iter().find(|t| t["name"] == "apply_edits").unwrap().to_string();
    for op in ["set", "add", "move", "remove"] {
        assert!(apply.contains(&format!("\"const\":\"{op}\"")), "{apply}");
    }
}

#[test]
fn lines_are_read_and_replaced_in_every_page() {
    let mut c = Client::new("lines");
    c.ok("create_project", json!({}));
    c.ok("create_page", json!({}));
    let found = c.ok("get_lines", json!({ "find": "セリフを書きます" }));
    assert_eq!(found["pages"][1]["lines"][0]["target"], "p1/b1", "{found}");
    let plan = c.ok("replace_text", json!({ "find": "セリフ", "replace": "文", "dry_run": true }));
    let done = c.ok("replace_text", json!({ "find": "セリフ", "replace": "文" }));
    assert_eq!(plan, done);
    let after = c.ok("get_lines", json!({ "pages": [2] }));
    assert_eq!(after["pages"][0]["version"], done["pages"][1]["version"]);
    assert!(after["pages"][0]["lines"][0]["text"].as_str().unwrap().contains("文を"), "{after}");
}

#[test]
fn a_page_locked_by_a_person_is_left_alone() {
    let mut c = Client::with_project("locked");
    c.ok("create_page", json!({}));
    let source = std::fs::read_to_string(c.page()).unwrap();
    let locked = source.replacen("schema = 1\n", "schema = 1\nlocked = true\n", 1);
    std::fs::write(c.page(), &locked).unwrap();

    let page = c.ok("get_page", json!({ "page": 1 }));
    assert_eq!(page["locked"], true, "{page}");
    assert!(c.ok("get_page", json!({ "page": 2 }))["locked"].is_null());
    assert_eq!(c.ok("get_book", json!({}))["locked_pages"], json!([1]));
    let version = &page["version"];
    let edits = json!([{ "op": "set", "target": "b1", "text": "変更" }]);
    for (tool, arguments) in [
        ("apply_edits", json!({ "page": 1, "version": version, "edits": edits, "dry_run": true })),
        ("apply_edits", json!({ "page": 1, "version": version, "edits": edits })),
        ("replace_page", json!({ "page": 1, "version": version, "source": source })),
        ("remove_page", json!({ "page": 1, "version": version })),
        ("undo", json!({ "target": 1, "version": version })),
    ] {
        let refused: Value = serde_json::from_str(&c.fails(tool, arguments)).unwrap();
        assert_eq!(refused["error"]["kind"], "page-locked", "{tool}: {refused}");
        assert!(refused["error"]["message"].as_str().unwrap().contains("ユーザーがロックを解除"), "{refused}");
    }
    // まとめて置き換えるときは、飛ばして知らせる
    let done = c.ok("replace_text", json!({ "find": "セリフ", "replace": "文" }));
    assert_eq!((&done["locked"], &done["pages"][0]["page"]), (&json!([1]), &json!(2)), "{done}");
    assert_eq!(std::fs::read_to_string(c.page()).unwrap(), locked);
}

#[test]
fn the_format_can_be_read_as_a_tool_and_as_a_resource() {
    let mut c = Client::new("format");
    let tool = c.call("get_format", json!({ "section": "all" }))["content"][0]["text"].clone();
    // 1度に全部は返さず、分けて読める
    let mut read = |args| c.call("get_format", args)["content"][0]["text"].as_str().unwrap().to_owned();
    let page = read(json!({}));
    assert!(page.contains("tail_to") && page.contains("pages/001.toml  ") && page.contains("section"), "{page}");
    assert!(page.len() * 10 < tool.as_str().unwrap().len() * 7, "{}", page.len());
    let whole = tool.as_str().unwrap();
    for (section, heading, word) in [
        ("page", "pages/001.toml\n", "tail_to"),
        ("book", "komagumi.toml\n", "outline_color"),
        ("layout", "コマ割りの演出\n", "めくる直前"),
        ("check", "検査と修正\n", "covers-keepout"),
        ("edit", "編集コマンド\n", "\"op\": \"add\""),
    ] {
        let part = read(json!({ "section": section }));
        // 頼んだ章だけが、そのまま入っている
        let chapter = whole.split("\n## ").find(|c| c.starts_with(heading)).unwrap();
        assert!(part.contains(chapter) && part.contains(word), "{section}: {part}");
        assert_eq!(part.matches("\n## ").count() + usize::from(part.starts_with("## ")), 1, "{section}: {part}");
        assert_eq!(part.contains("### めくり"), section == "layout", "{section}: {part}");
    }
    let uri = c.request("resources/list", json!({}))["result"]["resources"][0]["uri"].clone();
    assert_eq!(c.request("resources/read", json!({ "uri": uri }))["result"]["contents"][0]["text"], tool);
    for uri in ["komagumi://schema/page", "komagumi://schema/book"] {
        let text = c.request("resources/read", json!({ "uri": uri }))["result"]["contents"][0]["text"].clone();
        let schema: Value = serde_json::from_str(text.as_str().unwrap()).unwrap();
        assert_eq!(schema["additionalProperties"], false, "{schema}");
    }
    assert!(c.request("resources/read", json!({ "uri": "file:///etc/hostname" }))["error"].is_object());
}

/// ページの段に並ぶコマ。読む順
fn panels_in_order(c: &Client, page: u32) -> Vec<String> {
    let project = komagumi_core::Project::open(&c.root).unwrap();
    let page = project.parse_page(page, &project.page_source(page).unwrap()).unwrap();
    page.layout.rows.iter().flat_map(komagumi_core::manuscript::Row::ids).map(str::to_owned).collect()
}

#[test]
fn every_layout_can_be_applied_as_returned() {
    let mut c = Client::with_project("layouts");
    let all = c.ok("get_layouts", json!({}))["layouts"].take();
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), komagumi_core::templates::all().len());
    // コマを足していくときと、減らしていくとき
    for plan in all.iter().chain(all.iter().rev()) {
        assert!(!plan["good_for"].as_str().unwrap().is_empty() && plan["rows"].is_array(), "{plan}");
        let count = plan["count"].as_u64().unwrap();
        let found = c.ok("get_layouts", json!({ "page": 1, "count": count }));
        assert!(found["note"].is_null(), "{found}");
        let chosen = found["layouts"].as_array().unwrap().iter().find(|l| l["no"] == plan["no"]).unwrap();
        let request = json!({ "page": 1, "version": found["version"], "edits": chosen["edits"] });
        let done = c.ok("apply_edits", request);
        assert_eq!(done["panels"].as_array().unwrap().len() as u64, count, "{done}");
        assert_eq!(done["diagnostics"], json!([]), "{done}");
        // 返した段の順に読む。フキダシの入ったコマは残り、初めに読む
        let order = panels_in_order(&c, 1);
        assert_eq!((order.len() as u64, order[0].as_str()), (count, "p1"), "{plan}");
        let text = chosen["rows"].to_string();
        let places: Vec<_> = order.iter().map(|id| text.find(&format!("\"{id}\"")).unwrap()).collect();
        assert!(places.is_sorted(), "{order:?}: {text}");
    }
}

#[test]
fn layouts_are_narrowed_and_explain_what_cannot_be_used() {
    let mut c = Client::with_project("layout-limits");
    let before = std::fs::read_to_string(c.page()).unwrap();
    let all = c.call("get_layouts", json!({}));
    let (w, h) = jpeg_size(&all);
    assert!(w.max(h) < 1200 && w.min(h) > 800, "{w}×{h}");
    let four = c.ok("get_layouts", json!({ "count": 4 }));
    let four = four["layouts"].as_array().unwrap();
    assert!(four.len() > 1 && four.iter().all(|l| l["count"] == 4 && l["edits"].is_null()), "{four:?}");
    // ないコマ数なら、代わりの方法が分かる
    let none = c.ok("get_layouts", json!({ "count": 20 }));
    assert!(none["layouts"] == json!([]) && none["note"].as_str().unwrap().contains("1〜8"), "{none}");
    assert!(c.fails("get_layouts", json!({ "page": 9 })).contains("009.toml"));
    assert_eq!(std::fs::read_to_string(c.page()).unwrap(), before, "見るだけで書き込んだ");

    // 中身のあるコマが多すぎる
    let version = c.ok("get_page", json!({ "page": 1 }))["version"].clone();
    let edits = json!([
        { "op": "set", "target": "p2", "image": "assets/none.png" },
        { "op": "add", "balloon": { "id": "b2", "panel": "p3", "at": [0.5, 0.5], "text": "あ" } }
    ]);
    c.ok("apply_edits", json!({ "page": 1, "version": version, "edits": edits }));
    let found = c.ok("get_layouts", json!({ "page": 1 }));
    assert!(found["note"].as_str().unwrap().contains("3コマ以上"), "{found}");
    for l in found["layouts"].as_array().unwrap() {
        let fits = l["count"].as_u64().unwrap() >= 3;
        assert_eq!((l["edits"].is_array(), l["unusable"].is_null()), (fits, fits), "{l}");
    }

    // 人が変えたあとに古い版で使うと断られ、呼び直せば使える
    let edits = found["layouts"].as_array().unwrap().last().unwrap()["edits"].clone();
    std::fs::write(c.page(), std::fs::read_to_string(c.page()).unwrap() + "# メモ\n").unwrap();
    let stale = c.fails("apply_edits", json!({ "page": 1, "version": found["version"], "edits": edits }));
    let stale: Value = serde_json::from_str(&stale).unwrap();
    assert_eq!(stale["error"]["kind"], "stale-version");
    let again = c.ok("get_layouts", json!({ "page": 1, "count": 8 }));
    assert_eq!(again["version"], stale["current"]["version"]);
    let edits = &again["layouts"][0]["edits"];
    c.ok("apply_edits", json!({ "page": 1, "version": again["version"], "edits": edits }));

    // 編集ロック中は、使えない命令を渡さず、どうすればよいかを伝える
    let source = std::fs::read_to_string(c.page()).unwrap();
    std::fs::write(c.page(), source.replacen("schema = 1\n", "schema = 1\nlocked = true\n", 1)).unwrap();
    let locked = c.ok("get_layouts", json!({ "page": 1, "count": 8 }));
    assert_eq!((&locked["locked"], &locked["layouts"][0]["edits"]), (&json!(true), &Value::Null), "{locked}");
    assert!(locked["note"].as_str().unwrap().contains("ロック解除を依頼"), "{locked}");
}

/// 段階3の合格条件：AIが道具だけを使って、検査エラーを0件にできる
#[test]
fn a_storyboard_comes_before_the_artwork() {
    let mut c = Client::with_project("storyboard");
    let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }, { height = 1, panels = [\"p2\"] }]\n\
        [[panel]]\nid = \"p1\"\nart = \"屋上\"\n[[panel]]\nid = \"p2\"\n\
        [[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.8, 0.5]\ntext = \"わあ\"\n";
    let version = c.ok("get_page", json!({ "page": 1 }))["version"].clone();
    let made = c.ok("replace_page", json!({ "page": 1, "version": version, "source": source }));
    assert_eq!((&made["panels"][0]["art"], &made["panels"][0]["image"]), (&json!("屋上"), &Value::Null));
    assert_eq!(made["diagnostics"], json!([]), "組んでいる間は、絵がないことを知らせない");
    assert_eq!(c.ok("check", json!({}))["warnings"], 0);
    let printing = c.ok("check", json!({ "print": true }))["pages"][0]["diagnostics"].to_string();
    assert!(printing.contains("awaiting-art") && printing.contains("p1"), "{printing}");

    // 重ねると絵が変わる
    for tool in ["render_page", "render_overview"] {
        let args =
            |art: bool| if tool == "render_page" { json!({ "page": 1, "art": art }) } else { json!({ "art": art }) };
        let [plain, marked] = [false, true].map(|art| c.call(tool, args(art)));
        jpeg_size(&marked);
        assert_ne!(plain["content"][1]["data"], marked["content"][1]["data"], "{tool}");
    }

    let list = c.ok("get_art_list", json!({ "pages": [1] }));
    let arts = list["arts"].as_array().unwrap();
    assert_eq!(arts.iter().map(|a| a["state"].as_str().unwrap()).collect::<Vec<_>>(), ["waiting", "unwritten"]);
    assert_eq!((&arts[0]["lines"][0]["text"], arts[0]["balloons"].as_array().unwrap().len()), (&json!("わあ"), 1));
    assert!(arts[0]["pixels"]["color_350dpi"][0].as_u64().unwrap() > 1000, "{list}");

    let done = c.ok("export", json!({}));
    assert_eq!((&done["complete"], &done["awaiting_art"]), (&json!(true), &json!([{ "page": 1, "panel": "p1" }])));
    assert!(done["note"].as_str().unwrap().contains("image"), "{done}");
    let done = c.ok("export", json!({ "storyboard": true }));
    assert!(done["file"] == "out/storyboard.pdf" && done["awaiting_art"].is_null(), "{done}");
    assert!(c.fails("export", json!({ "storyboard": true, "format": "png" })).contains("ネーム"));
}

#[test]
fn errors_can_be_fixed_without_touching_files() {
    let mut c = Client::with_project("fix");
    let version = c.ok("get_page", json!({ "page": 1 }))["version"].clone();
    let long = "とても長いセリフを\n小さなフキダシに\n入れてしまった";
    let edits = json!([
        { "op": "set", "target": "b1", "at": [1.06, 0.40] },
        { "op": "add", "balloon": { "id": "b2", "panel": "p3", "at": [0.5, 0.5], "size": [20, 20], "text": long } }
    ]);
    c.ok("apply_edits", json!({ "page": 1, "version": version, "edits": edits }));

    let mut report = c.ok("check", json!({}));
    assert_eq!(report["errors"], 2, "{report:#}");
    for _ in 0..10 {
        let page = &report["pages"][0];
        let Some(d) = page["diagnostics"].as_array().unwrap().first() else { break };
        let request = json!({ "page": 1, "version": page["version"], "edits": [d["fixes"][0]] });
        c.ok("apply_edits", request);
        report = c.ok("check", json!({ "pages": [1] }));
    }
    assert_eq!((&report["errors"], &report["warnings"]), (&json!(0), &json!(0)), "{report:#}");

    let page = c.ok("get_page", json!({ "page": 1 }));
    // コメントは残っている
    assert!(page["source"].as_str().unwrap().contains("# image = \"assets/cut01.png\""));
    assert_eq!(page["all_pages"], json!([1]));
}

#[test]
fn a_page_comes_back_as_an_image() {
    let mut c = Client::with_project("render");
    let page = c.call("render_page", json!({ "page": 1 }));
    assert_eq!(jpeg_size(&page), (1062, 1500));
    let marked = c.call("render_page", json!({ "page": 1, "ids": true }));
    assert_eq!(jpeg_size(&marked), (1062, 1500));
    assert_ne!(page["content"][1], marked["content"][1]);
    let grid = c.call("render_page", json!({ "page": 1, "grid": true }));
    assert_eq!(jpeg_size(&grid), (1062, 1500));
    assert!(grid["content"][1] != page["content"][1] && grid["content"][1] != marked["content"][1]);
    // コマ1つなら大きく写る
    let (w, h) = jpeg_size(&c.call("render_page", json!({ "page": 1, "panel": "p2" })));
    assert!(w.max(h) > 900 && w < h, "{w}×{h}");
    assert!(c.fails("render_page", json!({ "page": 1, "panel": "p9" })).contains("p1, p2, p3"));
    assert!(!c.root.join("out").exists() && !c.root.join("fonts.lock").exists(), "見るだけで書き込んだ");
}

#[test]
fn all_pages_come_back_side_by_side() {
    let mut c = Client::with_project("overview");
    for _ in 0..4 {
        c.ok("create_page", json!({}));
    }
    let all = c.call("render_overview", json!({}));
    let (w, h) = jpeg_size(&all);
    assert!(w.max(h).abs_diff(1500) <= 1, "{w}×{h}");
    let about: Value = serde_json::from_str(all["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(about, json!({ "pages": [1, 2, 3, 4, 5], "complete": true }));
    // 見開き1つなら横長になる
    let (w, h) = jpeg_size(&c.call("render_overview", json!({ "pages": [3, 2] })));
    assert!(w > h, "{w}×{h}");
    // 1ページ目を右に置くと、2と3は別の見開きになる
    let (w, h) = jpeg_size(&c.call("render_overview", json!({ "pages": [3, 2], "first_side": "right" })));
    assert!(w < h, "{w}×{h}");
    assert!(c.fails("render_overview", json!({ "pages": [9] })).contains("009.toml"));
    assert!(!c.root.join("out").exists() && !c.root.join("fonts.lock").exists(), "見るだけで書き込んだ");
}

#[test]
fn a_stale_version_is_refused_with_the_current_page() {
    let mut c = Client::with_project("stale");
    let old = c.ok("get_page", json!({ "page": 1 }))["version"].clone();
    // 人が保存した
    let edited = std::fs::read_to_string(c.page()).unwrap().replace("書きます。", "直しました。");
    std::fs::write(c.page(), &edited).unwrap();

    let edits = json!([{ "op": "set", "target": "b1", "at": [0.5, 0.5] }]);
    let refused = c.fails("apply_edits", json!({ "page": 1, "version": old, "edits": edits }));
    let refused: Value = serde_json::from_str(&refused).unwrap();
    assert_eq!(refused["error"]["kind"], "stale-version");
    assert_eq!(std::fs::read_to_string(c.page()).unwrap(), edited);

    let version = &refused["current"]["version"];
    c.ok("apply_edits", json!({ "page": 1, "version": version, "edits": edits, "dry_run": true }));
    assert_eq!(std::fs::read_to_string(c.page()).unwrap(), edited);
    c.ok("apply_edits", json!({ "page": 1, "version": version, "edits": edits }));
    assert!(std::fs::read_to_string(c.page()).unwrap().contains("直しました。"));
}

#[test]
fn edits_can_be_undone_without_losing_what_a_person_did() {
    let mut c = Client::with_project("undo");
    let start = c.ok("get_page", json!({ "page": 1 }));
    let edits = json!([
        { "op": "set", "target": "b1", "at": [0.5, 0.5] },
        { "op": "set", "target": "p3", "border": false }
    ]);
    let edited = c.ok("apply_edits", json!({ "page": 1, "version": start["version"], "edits": edits }));
    // まとめた編集は、まとめて戻る。ページ番号は数でも読む
    let undone = c.ok("undo", json!({ "target": 1, "version": edited["version"] }));
    assert_eq!(undone["version"], start["version"], "{undone}");
    assert_eq!(undone["undone"], json!(["b1 の at を変更、p3 の border を変更"]));
    assert_eq!(undone["previous_version"], edited["version"]);
    let again = json!({ "target": "1", "version": start["version"], "to": undone["previous_version"] });
    assert_eq!(c.ok("undo", again)["version"], edited["version"]);

    // 人が直したことを知らずに戻そうとしたら断る
    let by_hand = std::fs::read_to_string(c.page()).unwrap().replace("書きます。", "直しました。");
    std::fs::write(c.page(), &by_hand).unwrap();
    let refused = c.fails("undo", json!({ "target": "1", "version": edited["version"] }));
    let refused: Value = serde_json::from_str(&refused).unwrap();
    assert_eq!(refused["error"]["kind"], "stale-version");
    assert_eq!(std::fs::read_to_string(c.page()).unwrap(), by_hand);
    // 知ったうえで戻すと、人が直した分だけが戻り、履歴に残る
    let undone = c.ok("undo", json!({ "target": "1", "version": refused["current"]["version"] }));
    assert_eq!(undone["version"], edited["version"]);
    let history = c.ok("get_history", json!({}));
    assert_eq!(history["total"], 3, "{history}");
    assert_eq!((&history["entries"][0]["undone"], &history["entries"][1]["current"]), (&json!(true), &json!(true)));

    let book = c.ok("get_book", json!({}));
    let edits = json!([{ "op": "set", "target": "book", "title": "別の題" }]);
    let renamed = c.ok("apply_book_edits", json!({ "version": book["version"], "edits": edits }));
    let undone = c.ok("undo", json!({ "target": "book", "version": renamed["version"] }));
    assert_eq!((&undone["version"], &undone["check"]["errors"]), (&book["version"], &json!(0)));
    assert!(c.fails("undo", json!({ "target": "表紙", "version": "x" })).contains("book"));
}

#[test]
fn pages_can_be_moved_and_removed() {
    let mut c = Client::with_project("pages");
    c.ok("create_page", json!({}));
    let last = c.ok(
        "create_page",
        json!({ "source": std::fs::read_to_string(c.page()).unwrap().replace("書きます。", "三です。") }),
    );
    let moved = c.ok("move_page", json!({ "page": 3, "version": last["version"], "to": 1 }));
    assert_eq!(moved["all_pages"], json!([1, 2, 3]));
    assert_eq!(moved["renumbered"][0], json!({ "from": 3, "to": 1 }), "{moved}");
    assert_eq!(c.ok("get_page", json!({ "page": 1 }))["version"], last["version"]);

    // 番号がずれたことを知らずに消そうとしたら断り、今そこにあるページを返す
    let refused = c.fails("remove_page", json!({ "page": 3, "version": last["version"] }));
    let refused: Value = serde_json::from_str(&refused).unwrap();
    assert_eq!(refused["error"]["kind"], "stale-version");
    let removed = c.ok("remove_page", json!({ "page": 1, "version": last["version"] }));
    assert_eq!(removed["all_pages"], json!([1, 2]));

    assert!(c.fails("undo", json!({ "target": "pages", "version": moved["version"] })).contains("get_history"));
    let undone = c.ok("undo", json!({ "target": "pages", "version": removed["version"] }));
    assert_eq!((&undone["version"], &undone["all_pages"]), (&moved["version"], &json!([1, 2, 3])), "{undone}");
    assert_eq!(undone["undone"], json!(["1ページを削除"]));
    assert_eq!(c.ok("get_page", json!({ "page": 1 }))["version"], last["version"]);
    let history = c.ok("get_history", json!({ "target": "pages" }));
    assert_eq!(
        (&history["entries"][1]["current"], &history["entries"][1]["version"]),
        (&json!(true), &moved["version"])
    );
}

#[test]
fn mistakes_come_back_as_text_the_ai_can_read() {
    let mut c = Client::new("mistakes");
    assert!(c.fails("get_page", json!({ "page": 1 })).contains("komagumi.toml"));
    c.ok("create_project", json!({}));
    assert!(c.fails("create_project", json!({})).contains("すでに"));
    assert!(c.fails("get_page", json!({ "page": 9 })).contains("009.toml"));
    assert!(c.fails("get_page", json!({ "pages": 1 })).contains("pages"));
    let apply = json!({ "page": 1, "version": "x", "edits": [{ "op": "delete", "target": "b1" }] });
    let refused = c.fails("apply_edits", apply);
    assert!(refused.starts_with("引数が正しくありません") && refused.contains("remove"), "{refused}");

    // 組めない原稿でも、直せるように中身を返す
    std::fs::write(c.page(), "schema = 1\nなに\n").unwrap();
    let page = c.ok("get_page", json!({ "page": 1 }));
    assert_eq!(page["source"], "schema = 1\nなに\n");
    assert!(page["error"].is_string() && page["version"].is_string(), "{page}");
    assert_eq!(c.ok("check", json!({}))["errors"], 1);
}

#[test]
fn images_outside_the_project_are_not_read() {
    let mut c = Client::with_project("outside");
    // 本当に読める画像を、フォルダの外に置く
    let name = format!("komagumi-mcp-secret-{}.png", std::process::id());
    let secret = std::env::temp_dir().join(&name);
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sample/preview.png"), &secret).unwrap();
    for path in [format!("../{name}"), format!("assets/../../{name}"), secret.display().to_string()] {
        let version = c.ok("get_page", json!({ "page": 1 }))["version"].clone();
        let edits = json!([{ "op": "set", "target": "p1", "image": path }]);
        let page = c.ok("apply_edits", json!({ "page": 1, "version": version, "edits": edits }));
        assert_eq!(page["panels"][0]["image"], Value::Null, "{path}");
        let d = &page["diagnostics"][0];
        assert_eq!(d["rule"], "image-unreadable");
        assert!(d["message"].as_str().unwrap().contains("外"), "{d}");
    }
    std::fs::remove_file(secret).unwrap();
}

#[test]
fn a_book_is_exported_inside_the_project() {
    let mut c = Client::with_project("export");
    let done = c.ok("export", json!({}));
    assert_eq!(done["complete"], true, "{done}");
    assert!(std::fs::read(c.root.join("out/book.pdf")).unwrap().starts_with(b"%PDF-"));
}

#[test]
fn an_electronic_book_has_a_cover_and_contents() {
    let mut c = Client::with_project("epub");
    let start = c.ok("get_book", json!({}));
    let edit = json!({ "op": "set", "target": "book", "authors": ["作者"] });
    c.ok("apply_book_edits", json!({ "version": start["version"], "edits": [edit] }));
    let page = c.ok("get_page", json!({ "page": 1 }));
    let edit = json!({ "op": "set", "target": "layout", "chapter": "第1話" });
    c.ok("apply_edits", json!({ "page": 1, "version": page["version"], "edits": [edit] }));
    let done = c.ok("export", json!({ "format": "epub", "height": 600 }));
    assert_eq!(
        (&done["complete"], &done["file"], &done["notes"]),
        (&json!(true), &json!("out/book.epub"), &json!(null))
    );
    let data = std::fs::read(c.root.join("out/book.epub")).unwrap();
    let text = String::from_utf8_lossy(&data);
    assert!(text.contains(">第1話</a>") && text.contains(">作者</dc:creator>"));
    assert!(c.fails("export", json!({ "format": "epub", "dpi": 300 })).contains("height"));
    assert!(c.fails("export", json!({ "format": "png", "height": 600 })).contains("dpi"));
}

#[test]
fn pages_are_exported_as_images() {
    let mut c = Client::with_project("images");
    c.ok("create_page", json!({}));
    for (format, name, magic) in [
        ("png", "png", &b"\x89PNG"[..]),
        ("jpeg", "jpg", b"\xFF\xD8\xFF"),
        ("jpg", "jpg", b"\xFF\xD8\xFF"),
        ("webp", "webp", b"RIFF"),
        ("psd", "psd", b"8BPS"),
    ] {
        let done = c.ok("export", json!({ "format": format, "dpi": 100 }));
        assert_eq!((&done["complete"], done["files"].as_array().unwrap().len()), (&json!(true), 2), "{done}");
        assert_eq!(done["files"][1]["file"], format!("out/002.{name}"));
        // 返ったパスで、そのまま開ける
        let path = done["files"][1]["path"].as_str().unwrap();
        assert!(std::fs::read(path).unwrap().starts_with(magic), "{format}");
    }
    let one = c.ok("export", json!({ "format": "png", "pages": [2] }));
    assert_eq!(one["files"].as_array().unwrap().len(), 1);
    assert!(c.fails("export", json!({ "dpi": 300 })).contains("format"));
    assert!(c.fails("export", json!({ "format": "png", "dpi": 5000 })).contains("1200"));
    assert!(c.fails("export", json!({ "format": "gif" })).contains("webp"));
}

#[test]
fn pages_are_exported_for_a_printer() {
    let mut c = Client::with_project("press");
    let done = c.ok("export", json!({ "for": "print-color" }));
    assert_eq!(done["files"][0]["file"], "out/print-color/001.psd", "{done}");
    let done = c.ok("export", json!({ "for": "kdp" }));
    assert!(done["file"] == "out/kdp/book.pdf" && done["notes"][0].as_str().unwrap().contains("24"), "{done}");
    let args = json!({ "format": "png", "color": "bw", "dpi": 100, "marks": true, "hidden_numbers": true });
    let done = c.ok("export", args);
    assert_eq!(done["files"][0]["file"], "out/print/001.png", "{done}");
    // 1pxに1ビットの、グレースケール
    let data = std::fs::read(done["files"][0]["path"].as_str().unwrap()).unwrap();
    assert_eq!(data[24..26], [1, 0]);
    assert!(c.fails("export", json!({ "for": "kdp", "dpi": 300 })).contains("for"));
    assert!(c.fails("export", json!({ "for": "shop" })).contains("print-mono"));
}

#[test]
fn a_whole_page_can_be_replaced_and_undone() {
    let mut c = Client::with_project("replace");
    let start = c.ok("get_page", json!({ "page": 1 }));
    let source = "schema = 1\n[layout]\ntop = 12\nrows = [{ height = 1, panels = [\"p1\"] }]\n[[panel]]\nid = \"p1\"\n\
        [[balloon]]\nid = \"t\"\npanel = \"page\"\nshape = \"none\"\nhorizontal = true\nat = [0.5, 0.055]\ntext = \"題名\"\n";
    let args = |version: &Value, source: &str| json!({ "page": 1, "version": version, "source": source });

    // 組めない原稿と、古い版は断り、何も変えない
    let before = std::fs::read_to_string(c.page()).unwrap();
    assert!(c.fails("replace_page", args(&start["version"], "schema = 1\nなに\n")).contains("001.toml"));
    let stale: Value = serde_json::from_str(&c.fails("replace_page", args(&json!("x"), source))).unwrap();
    assert_eq!(stale["error"]["kind"], "stale-version");
    let mut trial = args(&start["version"], source);
    trial["dry_run"] = true.into();
    c.ok("replace_page", trial);
    assert_eq!(std::fs::read_to_string(c.page()).unwrap(), before);

    let done = c.ok("replace_page", args(&start["version"], source));
    assert_eq!((&done["diagnostics"], &done["balloons"][0]["panel"]), (&json!([]), &json!("page")), "{done}");
    assert_eq!(std::fs::read_to_string(c.page()).unwrap(), source);
    let undone = c.ok("undo", json!({ "target": 1, "version": done["version"] }));
    assert_eq!((&undone["version"], &undone["undone"]), (&start["version"], &json!(["全文を書き換え"])));
    assert_eq!(std::fs::read_to_string(c.page()).unwrap(), before);
}

#[test]
fn a_book_can_be_made_with_tools_alone() {
    let mut c = Client::with_project("book");
    let book = c.ok("get_book", json!({}));
    assert_eq!((&book["styles"], &book["all_pages"]), (&json!(["normal", "shout"]), &json!([1])), "{book}");

    // 描き文字のスタイルを作り、それを使うページを足す
    let edits = json!([
        { "op": "set", "target": "book", "title": "十段の春" },
        { "op": "set", "target": "styles.sfx", "font": "gothic", "size": 44, "outline": 0.8 }
    ]);
    let edited = c.ok("apply_book_edits", json!({ "version": book["version"], "edits": edits }));
    assert_eq!((&edited["styles"][1], &edited["check"]["errors"]), (&json!("sfx"), &json!(0)), "{edited}");
    let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }]\n[[panel]]\nid = \"p1\"\n\
        [[balloon]]\nid = \"s1\"\npanel = \"p1\"\nshape = \"none\"\nstyle = \"sfx\"\nat = [0.5, 0.5]\ntext = \"ドン\"\n";
    let page = c.ok("create_page", json!({ "source": source }));
    assert_eq!((&page["page"], &page["diagnostics"]), (&json!(2), &json!([])), "{page}");
    assert_eq!(c.ok("create_page", json!({ "page": 5 }))["balloons"][0]["id"], "b1");
    assert_eq!(c.ok("get_book", json!({}))["all_pages"], json!([1, 2, 5]));

    // 今あるページと、間違った原稿は断る
    assert!(c.fails("create_page", json!({ "page": 1 })).contains("既に"));
    assert!(c.fails("create_page", json!({ "source": "schema = 1\nなに\n" })).contains("006.toml"));
    assert!(!c.root.join("pages/006.toml").exists());

    // ページが使っているスタイルは消せない
    let version = edited["version"].clone();
    let before = std::fs::read_to_string(c.root.join("komagumi.toml")).unwrap();
    let remove = json!([{ "op": "remove", "target": "styles.sfx" }]);
    let refused = c.fails("apply_book_edits", json!({ "version": version, "edits": remove }));
    assert!(refused.contains("2ページ") && refused.contains("sfx"), "{refused}");
    // 作品フォルダの外の書体は、AIからは指定できない
    let font = json!([{ "op": "set", "target": "styles.sfx", "font": "../secret.ttf" }]);
    assert!(c.fails("apply_book_edits", json!({ "version": version, "edits": font })).contains("外"));
    let none = json!([{ "op": "set", "target": "styles.sfx", "font": "none.ttf" }]);
    assert!(c.fails("apply_book_edits", json!({ "version": version, "edits": none })).contains("none.ttf"));
    let stale = c.fails("apply_book_edits", json!({ "version": book["version"], "edits": edits }));
    let stale: Value = serde_json::from_str(&stale).unwrap();
    assert_eq!((&stale["error"]["kind"], &stale["current"]["version"]), (&json!("stale-version"), &version));
    assert_eq!(std::fs::read_to_string(c.root.join("komagumi.toml")).unwrap(), before);
}

#[test]
fn a_broken_book_can_be_repaired() {
    let mut c = Client::with_project("repair");
    let path = c.root.join("komagumi.toml");
    let broken = std::fs::read_to_string(&path).unwrap().replace("size = 20", "size = -20");
    std::fs::write(&path, broken).unwrap();
    let book = c.ok("get_book", json!({}));
    assert!(book["error"].as_str().unwrap().contains("styles.normal"), "{book}");
    let edits = json!([{ "op": "set", "target": "styles.normal", "size": 20 }]);
    let fixed = c.ok("apply_book_edits", json!({ "version": book["version"], "edits": edits }));
    assert_eq!(fixed["check"]["errors"], 0, "{fixed}");
}

#[test]
fn the_editor_can_see_what_the_ai_is_doing() {
    let mut c = Client::with_project("activity");
    c.ok("get_page", json!({ "page": 1 }));
    let seen = komagumi_core::activity::current(&c.root).unwrap();
    assert_eq!((seen.what.as_str(), seen.page, seen.edits, seen.running), ("ページを読む", Some(1), false, false));
    // 編集画面が追いかけられるように、書き換えたページが分かる
    let edited = |c: &mut Client, tool: &str, args: Value| {
        let done = c.ok(tool, args);
        let seen = komagumi_core::activity::current(&c.root).unwrap();
        (done["version"].clone(), seen.edits.then_some(seen.page).flatten())
    };
    let (version, page) = edited(&mut c, "create_page", json!({}));
    assert_eq!(page, Some(2));
    assert_eq!(edited(&mut c, "move_page", json!({ "page": 2, "version": version, "to": 1 })).1, Some(1));
    let edits = json!([{ "op": "set", "target": "b1", "at": [0.5, 0.5] }]);
    let (version, page) = edited(&mut c, "apply_edits", json!({ "page": 2, "version": version, "edits": edits }));
    assert_eq!(page, Some(2));
    assert_eq!(edited(&mut c, "undo", json!({ "target": "2", "version": version })).1, Some(2));
    assert_eq!(edited(&mut c, "export", json!({})).1, None);
    c.fails("get_page", json!({ "page": 9 }));
    assert_eq!(komagumi_core::activity::current(&c.root).unwrap().page, Some(9));
    // 原稿の履歴と同じ場所なので、Gitの記録には入らない
    assert_eq!(std::fs::read_to_string(c.root.join(".komagumi/.gitignore")).unwrap(), "*\n");
}

#[test]
fn an_english_comic_is_created() {
    let mut c = Client::new("english");
    c.ok("create_project", json!({ "language": "en", "title": "Melon Bread" }));
    let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\", \"p2\"] }]\n[[panel]]\nid = \"p1\"\n\
        [[panel]]\nid = \"p2\"\n[[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.5, 0.3]\ntext = \"Hi, **Ken!**\"\n";
    let page = c.ok("create_page", json!({ "source": source }));
    assert_eq!(page["diagnostics"], json!([]), "{page}");
    let book = c.ok("get_book", json!({}));
    let source = book["source"].as_str().unwrap();
    assert!(source.contains("language = \"en\"") && source.contains("title = \"Melon Bread\""), "{source}");
}

#[test]
fn a_work_is_translated_with_tools_alone() {
    let mut c = Client::with_project("edition");
    let version = c.ok("get_book", json!({}))["version"].clone();
    let title = json!([{ "op": "set", "target": "en", "title": "In Time" }]);
    c.ok("apply_book_edits", json!({ "version": version, "edits": title }));
    let lines = c.ok("get_lines", json!({ "edition": "en" }));
    let ids: Vec<_> = lines["pages"][0]["lines"].as_array().unwrap().iter().map(|l| l["target"].clone()).collect();
    assert!(lines["pages"][0]["lines"][0]["original"].is_string(), "{lines}");
    let version = c.ok("get_page", json!({ "page": 1, "edition": "en" }))["version"].clone();
    let edits: Vec<_> = ids.iter().map(|id| json!({ "op": "set", "target": id, "text": "Yes!" })).collect();
    let done = c.ok("apply_edits", json!({ "page": 1, "version": version, "edits": edits, "edition": "en" }));
    assert!(!done.to_string().contains("untranslated"), "{done}");
    // 日本語のセリフは変わらない
    let japanese = c.ok("get_lines", json!({}));
    assert!(!japanese.to_string().contains("Yes!"), "{japanese}");
    let out = c.ok("export", json!({ "format": "epub", "edition": "en" }));
    assert!(out.to_string().replace("\\\\", "/").contains("out/en/book.epub"), "{out}");
    assert!(c.root.join("out/en/book.epub").is_file());
}

#[test]
fn tools_are_described_in_english() {
    let japanese = |text: &str| text.contains(|c| matches!(c, 'ぁ'..='ヿ' | '一'..='鿿'));
    let mut client = Client::speaking("in-english", "en");
    let tools = client.request("tools/list", json!({}))["result"]["tools"].take();
    for tool in tools.as_array().unwrap() {
        assert!(tool["annotations"]["title"].is_string(), "名前がない: {}", tool["name"]);
        assert!(!japanese(&tool.to_string()), "{tool}");
    }
    let resources = client.request("resources/list", json!({})).to_string();
    assert!(!japanese(&resources), "{resources}");
    // 書き方の説明も英語になり、見出しごとに分けて読める
    for (section, heading) in [
        ("page", "## pages/001.toml"),
        ("book", "## komagumi.toml"),
        ("layout", "## Layout direction"),
        ("check", "## Check and fix"),
        ("edit", "## Edit commands"),
    ] {
        let guide = client.request("tools/call", json!({ "name": "get_format", "arguments": { "section": section } }));
        let guide = guide["result"]["content"][0]["text"].as_str().unwrap();
        assert!(guide.contains(heading) && guide.matches("\n## ").count() <= 1, "{section}: {guide}");
    }
    // 言葉を省くと、説明と同じ英語の作品になる
    client.ok("create_project", json!({}));
    let book = client.ok("get_book", json!({}));
    assert!(book["source"].as_str().unwrap().contains("language = \"en\""), "{book}");
    let layouts = client.ok("get_layouts", json!({ "page": 1 }));
    assert!(layouts["layouts"][0]["edits"].is_array() && !japanese(&layouts.to_string()), "{layouts}");
    assert!(!japanese(&client.ok("get_layouts", json!({ "count": 20 })).to_string()));
    let refused = client.fails("apply_edits", json!({ "page": 1, "edits": [] }));
    assert!(refused.starts_with("Invalid arguments") && !japanese(&refused), "{refused}");
}
