//! JSON Schemaが、読み込みと同じ原稿を受け付け、同じ書き間違いを見つけることを確かめる。

use std::path::Path;

use komagumi_core::manuscript::{parse_book, parse_page};
use komagumi_core::{FORMAT_GUIDES, Project, schema};
use serde_json::Value;

/// 見つかった間違い。なければ空
fn errors(schema: &schemars::Schema, source: &str) -> Vec<String> {
    let value: Value = toml::from_str(source).unwrap();
    let validator = jsonschema::validator_for(schema.as_value()).unwrap();
    validator.iter_errors(&value).map(|e| format!("{}: {e}", e.instance_path())).collect()
}

const PAGE: &str = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }]\n[[panel]]\nid = \"p1\"\n\
    [[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.5, 0.5]\ntext = \"あ\"\n";

#[test]
fn samples_and_examples_are_accepted() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sample");
    let project = Project::open(&root).unwrap();
    let none = Vec::<String>::new();
    assert_eq!(errors(&schema::book(), &std::fs::read_to_string(root.join("komagumi.toml")).unwrap()), none);
    for n in project.page_numbers().unwrap() {
        assert_eq!(errors(&schema::page(), &project.page_source(n).unwrap()), none);
    }
    // 書き方の説明にある例
    for guide in FORMAT_GUIDES {
        let guide = guide.replace("\r\n", "\n");
        let examples = guide.split("```toml\n").skip(1).map(|s| s.split("```").next().unwrap());
        let (pages, books): (Vec<&str>, Vec<&str>) =
            examples.filter(|s| s.starts_with("schema")).partition(|s| s.contains("[[panel]]"));
        assert!(!pages.is_empty() && !books.is_empty());
        pages.iter().for_each(|s| assert_eq!(errors(&schema::page(), s), none));
        books.iter().for_each(|s| assert_eq!(errors(&schema::book(), s), none));
    }
}

#[test]
fn mistakes_are_refused_by_both() {
    let book = parse_book("schema = 1", "b").unwrap();
    assert_eq!(errors(&schema::page(), PAGE), Vec::<String>::new());
    parse_page(PAGE, "p", &book).unwrap();
    for (from, to) in [
        ("schema = 1", "schema = 2"),
        ("text", "txet"),
        ("at = [0.5, 0.5]", "at = [0.5]"),
        ("at = [0.5, 0.5]", "at = [0.5, 0.5]\nshape = \"star\""),
        ("at = [0.5, 0.5]", "at = [0.5, 0.5]\ntail_to = 0.5"),
        ("id = \"p1\"\n", "id = \"p1\"\nzoom = 0.5\n"),
        ("id = \"p1\"\n", "id = \"p1\"\nbleed = [\"up\"]\n"),
        ("id = \"p1\"\n", "id = \"p1\"\ncutout = { edges = [\"top\"] }\n"),
        ("id = \"p1\"\n", "id = \"p1\"\ncutout = { image = \"a.png\", height = 0 }\n"),
    ] {
        let source = PAGE.replacen(from, to, 1);
        assert_ne!(source, PAGE);
        assert!(!errors(&schema::page(), &source).is_empty(), "{to}");
        assert!(parse_page(&source, "p", &book).is_err(), "{to}");
    }
    for source in ["schema = 1\n[page]\nsiez = [1, 2]", "schema = 1\n[styles.x]\nsize = 20", "title = \"a\""] {
        assert!(!errors(&schema::book(), source).is_empty() && parse_book(source, "b").is_err(), "{source}");
    }
}

/// エディタに出る説明が、全部の項目にある
#[test]
fn every_item_is_described() {
    fn walk(v: &Value, at: &str) {
        let Some(o) = v.as_object() else { return };
        for (name, item) in o.get("properties").and_then(Value::as_object).into_iter().flatten() {
            assert!(item["description"].is_string(), "{at}.{name}: {item}");
        }
        o.iter().for_each(|(k, v)| walk(v, &format!("{at}/{k}")));
    }
    for text in [schema::page(), schema::book()].map(|s| s.as_value().to_string()) {
        assert!(!text.contains("null") && !text.contains("0000"), "{text}");
    }
    walk(schema::page().as_value(), "page");
    walk(schema::book().as_value(), "book");
}
