//! 読み込みと描画を別のスレッドで行い、画面を止めない。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use komagumi_core::compose::Guides;
use komagumi_core::manuscript::Language;

use crate::loader::{Draft, Loader, Update};

/// ファイルの変化を調べる間隔
const INTERVAL: Duration = Duration::from_millis(500);

/// 画面からの頼み
pub enum Request {
    /// 見ているページと、並べて見る向かいのページ、必要な解像度、重ねる表示
    Look(u32, Option<u32>, f32, Guides),
    /// 印刷するときだけの注意も出すか
    Printing(bool),
    /// まだ保存していない変更を絵に入れる。`None` でやめる
    Draft(Option<Draft>),
    /// このページを書き換えたので、すぐに読み直す。変わっていなくても、読み直した結果を知らせる
    Rescan(u32),
    /// どの言葉の版を見るか。全部のページを読み直す
    Edition(Option<Language>),
    /// ページの並びを変えたので、全部のページを読み直す
    Restart,
}

/// 1つの作品を見張る。捨てるとスレッドも終わる
pub struct Worker {
    requests: Sender<(u64, Request)>,
    updates: Receiver<Update>,
    last: u64,
}

impl Worker {
    /// `wake` は、知らせが届いたことを画面に伝える
    pub fn new(root: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (requests, received) = channel();
        let (sender, updates) = channel();
        std::thread::spawn(move || run(Loader::new(root), &received, &sender, wake));
        Self { requests, updates, last: 0 }
    }

    /// 頼みの番号を返す。`PageView::seen` がこれ以上なら、頼みのあとに読んだもの
    pub fn tell(&mut self, request: Request) -> u64 {
        self.last += 1;
        let _ = self.requests.send((self.last, request));
        self.last
    }

    pub fn updates(&self) -> impl Iterator<Item = Update> {
        self.updates.try_iter()
    }
}

fn run(mut loader: Loader, requests: &Receiver<(u64, Request)>, updates: &Sender<Update>, wake: impl Fn()) {
    let mut scanned: Option<Instant> = None;
    loop {
        let wait = match scanned {
            Some(at) if !loader.busy() => INTERVAL.saturating_sub(at.elapsed()),
            _ => Duration::ZERO,
        };
        match requests.recv_timeout(wait) {
            // たまっていた分をまとめて受け取り、最後の状態だけを描く
            Ok(first) => {
                for (number, request) in std::iter::once(first).chain(requests.try_iter()) {
                    loader.seen = number;
                    match request {
                        Request::Look(page, other, dpi, guides) => loader.look_at(page, other, dpi, guides),
                        Request::Printing(printing) => loader.set_printing(printing),
                        Request::Draft(draft) => loader.set_draft(draft),
                        Request::Rescan(page) => {
                            loader.reread(page);
                            scanned = None;
                        }
                        Request::Edition(edition) => {
                            loader.set_edition(edition);
                            loader.restart();
                            scanned = None;
                        }
                        Request::Restart => {
                            loader.restart();
                            scanned = None;
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let mut found = vec![];
        if scanned.is_none_or(|at| at.elapsed() >= INTERVAL) {
            found.extend(loader.scan());
            scanned = Some(Instant::now());
        }
        found.extend(loader.step());
        for update in found {
            if updates.send(update).is_err() {
                return;
            }
            wake();
        }
    }
}
