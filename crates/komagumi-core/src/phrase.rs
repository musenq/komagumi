//! 日本語の文の切れ目を探す。自動の改行が、言葉の途中に入らないようにするため。
//!
//! BudouXのデータを使う。前後3文字ずつの並びに付いた点数を足し、正なら切れ目とみなす。

use std::collections::HashMap;
use std::sync::LazyLock;

/// 文字と文字の間の切れやすさ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joint {
    /// 文節の切れ目。改行に向く
    Phrase,
    /// 単語の切れ目だが、助詞の前など、続けて読みたい所
    Word,
    /// 言葉の途中
    Inside,
}

/// 見る範囲の始まりと終わり（切れ目からの文字数）。並びはBudouXの決めたもの
const WINDOWS: [(&str, isize, isize); 13] = [
    ("UW1", -3, -2),
    ("UW2", -2, -1),
    ("UW3", -1, 0),
    ("UW4", 0, 1),
    ("UW5", 1, 2),
    ("UW6", 2, 3),
    ("BW1", -2, 0),
    ("BW2", -1, 1),
    ("BW3", 0, 2),
    ("TW1", -3, 0),
    ("TW2", -2, 1),
    ("TW3", -1, 2),
    ("TW4", 0, 3),
];

struct Model {
    scores: HashMap<String, HashMap<String, i32>>,
    total: i32,
}

impl Model {
    fn new(json: &str) -> Self {
        // 内蔵のデータなので、読めないことはない。読めなければ、どこも切れ目にしない
        let scores: HashMap<String, HashMap<String, i32>> = serde_json::from_str(json).unwrap_or_default();
        let total = scores.values().flat_map(HashMap::values).sum();
        Self { scores, total }
    }

    /// `i` 文字目の前で切れるか
    fn splits(&self, chars: &[char], i: usize) -> bool {
        let score: i32 = WINDOWS
            .iter()
            .filter_map(|&(name, from, to)| {
                let range = i.checked_add_signed(from)?..i.checked_add_signed(to)?;
                let key: String = chars.get(range)?.iter().collect();
                self.scores.get(name)?.get(&key)
            })
            .sum();
        score * 2 > self.total
    }
}

static PHRASES: LazyLock<Model> = LazyLock::new(|| Model::new(include_str!("phrase/ja.json")));
static WORDS: LazyLock<Model> = LazyLock::new(|| Model::new(include_str!("phrase/ja_word.json")));

/// 文字と文字の間を順に調べる。`joints[i]` は `i` 文字目と次の文字の間
pub fn joints(chars: &[char]) -> Vec<Joint> {
    (1..chars.len())
        .map(|i| match (WORDS.splits(chars, i), PHRASES.splits(chars, i)) {
            // 文節のデータだけが認めた所は、言葉の途中のことがある（「しま／おう」）
            (true, true) => Joint::Phrase,
            (true, false) => Joint::Word,
            (false, _) => Joint::Inside,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str, at: impl Fn(Joint) -> bool) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::new();
        for (i, joint) in std::iter::once(None).chain(joints(&chars).into_iter().map(Some)).enumerate() {
            if joint.is_some_and(&at) {
                out.push('/');
            }
            out.push(chars[i]);
        }
        out
    }

    #[test]
    fn phrases_and_words_are_found() {
        let phrases = |s| split(s, |j| j == Joint::Phrase);
        assert_eq!(phrases("今日はとても天気がいいので"), "今日は/とても/天気が/いいので");
        assert_eq!(phrases("残りのページも仕上げてしまおう"), "残りの/ページも/仕上げてしまおう");
        assert_eq!(split("跳び箱の手前で", |j| j != Joint::Inside), "跳び箱/の/手前/で");
        assert_eq!((joints(&[]), joints(&['あ'])), (vec![], vec![]));
    }
}
