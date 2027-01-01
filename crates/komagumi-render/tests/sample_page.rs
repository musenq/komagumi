//! テスト用の作品（`tests/sample`）の全ページを描き、基準画像と比べる。
//! 見た目を意図して変えたときは `UPDATE_GOLDEN=1 cargo test` で基準画像を更新する。

use std::path::Path;

use komagumi_core::{Project, compose};
use komagumi_render::{Area, Options, render};

fn compare(number: u32, golden: &str) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let project = Project::open(here.join("tests/sample")).unwrap();
    let scene = compose(&project, &project.page(number).unwrap()).unwrap();
    assert!(scene.diagnostics.is_empty(), "{:?}", scene.diagnostics);
    let page = render(&scene, Options { dpi: 72.0, area: Area::Bleed }).unwrap();

    let golden = here.join("tests/golden").join(golden);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        page.save_png(&golden).unwrap();
    }
    let expected = image::open(&golden).unwrap().into_rgb8();
    assert_eq!((page.width, page.height), expected.dimensions());
    // CPUごとの丸めの差だけを許す
    let far = page.rgb.iter().zip(expected.as_raw()).filter(|(a, b)| a.abs_diff(**b) > 8).count();
    assert!(far * 10_000 < page.rgb.len(), "{far} 個の値が基準画像と違います");
}

#[test]
fn sample_page_matches_the_golden_image() {
    compare(1, "sample.png");
}

/// トゲ、雲、ルビ、自動の改行、書体の使い分け、白フチ
#[test]
fn second_page_matches_the_golden_image() {
    compare(2, "sample-2.png");
}
