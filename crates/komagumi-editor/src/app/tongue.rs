//! 画面の言葉の切り替え。作品の言葉は変わらない。

use std::path::PathBuf;

use eframe::egui;
use komagumi_core::locale;
use komagumi_core::manuscript::Language;
use komagumi_core::{tr, trf};

/// 画面の言葉の選び方
#[derive(Default)]
pub struct Tongue {
    /// 選んだ言葉を書いておくファイル。なければ、閉じるまでの間だけ変わる
    file: Option<PathBuf>,
    /// 選んである言葉。`None` なら、OSに合わせる
    choice: Option<Language>,
}

impl Tongue {
    pub fn kept_in(file: Option<PathBuf>) -> Self {
        let choice = file.as_deref().and_then(locale::chosen);
        Self { file, choice }
    }

    /// 選ぶためのメニューの中身。変えたら `true`
    pub(super) fn menu(&mut self, ui: &mut egui::Ui) -> Result<bool, String> {
        // 訳さない：読めない言葉になっていても見つけられるよう、それぞれの言葉で書く
        let names = [(None, "自動 (Auto)"), (Some(Language::Ja), "日本語"), (Some(Language::En), "English")];
        ui.weak(heading());
        for (choice, name) in names {
            if ui.radio(self.choice == choice, name).clicked() {
                ui.close();
                return self.choose(choice).map(|()| true);
            }
        }
        ui.weak(tr!("作品の言語は変わりません", "The language of your project does not change"));
        Ok(false)
    }

    fn choose(&mut self, choice: Option<Language>) -> Result<(), String> {
        self.choice = choice;
        locale::speak(choice.unwrap_or_else(locale::detect));
        let Some(file) = &self.file else { return Ok(()) };
        locale::choose(file, choice).map_err(|e| {
            let file = file.display();
            trf!(
                "表示言語を保存できませんでした。次に開くと元に戻ります（{file}: {e}）",
                "The display language could not be saved, so it will go back the next time you open the editor ({file}: {e})"
            )
        })
    }
}

pub(super) fn heading() -> &'static str {
    // 訳さない：両方の言葉で書いてある
    "表示言語 / Display language"
}
