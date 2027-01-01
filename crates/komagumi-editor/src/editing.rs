//! 書いているセリフと、その保存。AIやほかのアプリの変更を消さないように、ファイルの今の内容と比べてから書く。

use std::path::Path;

use komagumi_core::edit::{ApplyError, Edit, Request, apply_request, version};
use komagumi_core::manuscript::Language;
use komagumi_core::{Error, Project, tr};

pub struct Editing {
    pub page: u32,
    /// フキダシのID
    pub id: String,
    /// 書き始めたとき（か、最後に保存したとき）にファイルにあったセリフ
    base: String,
    pub text: String,
    pub problem: Option<Problem>,
}

/// 保存できない理由
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// 書いている間に、ファイルの同じセリフがこう変わった
    Changed(String),
    /// 書いている間に、フキダシが消えた
    Gone,
    /// 書き込めない
    Failed(String),
}

/// ファイルの内容に合わせた結果
#[derive(Debug, PartialEq, Eq)]
pub enum Synced {
    Same,
    /// 書きかけはなかったので、ファイルのセリフに替えた
    Replaced,
    /// 書きかけはなく、フキダシが消えた
    Closed,
}

impl Editing {
    pub fn new(page: u32, id: String, text: String) -> Self {
        Self { page, id, base: text.clone(), text, problem: None }
    }

    /// 保存していない変更があるか
    pub fn dirty(&self) -> bool {
        self.text != self.base
    }

    /// ファイルを読み直したときに、今のセリフを伝える
    pub fn sync(&mut self, file: Option<&str>) -> Synced {
        match file {
            None if self.dirty() => self.problem = Some(Problem::Gone),
            None => return Synced::Closed,
            Some(file) if file == self.base => {
                // 書き込めなかった理由は、次に保存できるまで残す
                if !matches!(self.problem, Some(Problem::Failed(_))) {
                    self.problem = None;
                }
            }
            Some(file) if !self.dirty() || file == self.text => {
                let replaced = file != self.text;
                self.take(file.to_owned());
                if replaced {
                    return Synced::Replaced;
                }
            }
            Some(file) => self.problem = Some(Problem::Changed(file.to_owned())),
        }
        Synced::Same
    }

    /// 書きかけを捨てて、このセリフにする
    fn take(&mut self, text: String) {
        self.base.clone_from(&text);
        self.text = text;
        self.problem = None;
    }

    /// 書きかけを捨てて、ファイルにあるセリフに戻す
    pub fn discard(&mut self) {
        let file = match self.problem.take() {
            Some(Problem::Changed(file)) => file,
            _ => self.base.clone(),
        };
        self.take(file);
    }

    /// ファイルのほうを書きかけで上書きしてよいことにする。前のセリフは履歴に残る
    pub fn insist(&mut self) {
        if let Some(Problem::Changed(file)) = self.problem.take() {
            self.base = file;
        }
    }

    /// 保存する。ほかの場所が変わっていても、その変更は残る。`edition` は、どの言葉の版のセリフか
    pub fn save(&mut self, root: &Path, edition: Option<Language>) -> Result<(), Problem> {
        if matches!(self.problem, Some(Problem::Failed(_))) {
            self.problem = None;
        }
        let result = match &self.problem {
            Some(p) => Err(p.clone()),
            None if !self.dirty() => Ok(()),
            None => save((root, edition), self.page, &self.id, &self.base, &self.text),
        };
        match &result {
            Ok(()) => self.base.clone_from(&self.text),
            Err(p) => self.problem = Some(p.clone()),
        }
        result
    }
}

fn save(
    (root, edition): (&Path, Option<Language>),
    page: u32,
    id: &str,
    base: &str,
    text: &str,
) -> Result<(), Problem> {
    const TRIES: usize = 5;
    let failed = |e: Error| Problem::Failed(e.to_string());
    let project = Project::open_as(root, edition).map_err(failed)?;
    for _ in 0..TRIES {
        let source = project.page_source(page).map_err(failed)?;
        let read = project.parse_page(page, &source).map_err(failed)?;
        let file = read.balloons.iter().find(|b| b.id == id).ok_or(Problem::Gone)?;
        if file.words() == text {
            return Ok(());
        }
        if file.words() != base {
            return Err(Problem::Changed(file.words().to_owned()));
        }
        let values = [("text".to_owned(), text.into())].into_iter().collect();
        let edits = vec![Edit::Set { target: id.into(), values }];
        match apply_request(&project, page, &Request { version: version(&source), edits }, false) {
            Ok(_) => return Ok(()),
            // 読んでから書くまでの間に変わった。もう一度読んで比べる
            Err(ApplyError::Stale { .. }) => {}
            Err(ApplyError::Failed(e)) => return Err(failed(e)),
        }
    }
    Err(Problem::Failed(
        tr!(
            "他のアプリが同じページを連続して書き換えています。少し待ってから再度保存してください",
            "Another app is repeatedly modifying this page. Wait a moment and try saving again"
        )
        .into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{PAGE, Work};

    fn page(work: &Work) -> String {
        std::fs::read_to_string(work.0.join("pages/001.toml")).unwrap()
    }

    fn started() -> Editing {
        Editing::new(1, "b1".into(), "おはよう".into())
    }

    #[test]
    fn other_changes_survive() {
        let work = Work::new("merge");
        let mut e = started();
        e.text = "おはよう\nございます".into();
        // 書いている間に、AIが別のフキダシを直し、メモも足した
        work.write("pages/001.toml", &format!("# AIのメモ\n{}", PAGE.replace("こんにちは", "こんばんは")));
        assert_eq!(e.save(&work.0, None), Ok(()));
        assert!(!e.dirty());
        let saved = page(&work);
        for part in ["# AIのメモ", "こんばんは", "おはよう\nございます"] {
            assert!(saved.contains(part), "{saved}");
        }
    }

    #[test]
    fn same_line_is_never_overwritten_silently() {
        let work = Work::new("same");
        work.write("pages/001.toml", &PAGE.replace("おはよう", "AIの文"));
        let mut e = started();
        e.text = "私の文".into();
        assert_eq!(e.save(&work.0, None), Err(Problem::Changed("AIの文".into())));
        assert!(page(&work).contains("AIの文") && e.text == "私の文");
        // 決めるまでは、何度保存しても断る
        assert!(e.save(&work.0, None).is_err());
        e.insist();
        assert_eq!(e.save(&work.0, None), Ok(()));
        assert!(page(&work).contains("私の文"));
        // 上書きした文にも戻せる
        use komagumi_core::history::{Step, Target, travel};
        travel(&work.0, Target::Page(1), None, Step::Undo).unwrap();
        assert!(page(&work).contains("AIの文"));
    }

    #[test]
    fn discarding_takes_the_text_in_the_file() {
        let mut e = started();
        e.text = "私の文".into();
        e.sync(Some("AIの文"));
        assert_eq!(e.problem, Some(Problem::Changed("AIの文".into())));
        e.discard();
        assert_eq!((e.text.as_str(), e.dirty(), e.problem), ("AIの文", false, None));
    }

    #[test]
    fn file_is_followed_while_nothing_is_written() {
        let mut e = started();
        assert_eq!(e.sync(Some("おはよう")), Synced::Same);
        assert_eq!(e.sync(Some("やあ")), Synced::Replaced);
        assert_eq!((e.text.as_str(), e.dirty()), ("やあ", false));
        assert_eq!(e.sync(None), Synced::Closed);
        // 書きかけがあれば残す
        e.text = "やあやあ".into();
        assert_eq!(e.sync(None), Synced::Same);
        assert_eq!((e.text.as_str(), e.problem.clone()), ("やあやあ", Some(Problem::Gone)));
        // 相手が元に戻したら、続けて書ける
        e.sync(Some("やあ"));
        assert_eq!(e.problem, None);
    }

    #[test]
    fn unreadable_page_is_not_touched() {
        let work = Work::new("unreadable");
        work.write("pages/001.toml", "schema = ");
        let mut e = started();
        e.text = "私の文".into();
        assert!(matches!(e.save(&work.0, None), Err(Problem::Failed(_))));
        assert_eq!(page(&work), "schema = ");
        // 直ったら、そのまま保存できる
        work.write("pages/001.toml", PAGE);
        assert_eq!(e.save(&work.0, None), Ok(()));
    }

    #[test]
    fn empty_and_many_lines_can_be_saved() {
        let work = Work::new("odd");
        for text in ["", "一\n\n二\n", "「\"引用\"」\\n", "｜漢字《かんじ》"] {
            let project = Project::open(&work.0).unwrap();
            let now = project.page(1).unwrap().balloons[0].text.clone();
            let mut e = Editing::new(1, "b1".into(), now);
            e.text = text.into();
            assert_eq!(e.save(&work.0, None), Ok(()), "{text:?}");
            assert_eq!(project.page(1).unwrap().balloons[0].text, text);
        }
    }
}
