//! 読み込みと描画を別のスレッドで行い、画面を止めない。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use crate::loader::{Loader, Update};

/// ファイルの変化を調べる間隔
const INTERVAL: Duration = Duration::from_millis(500);

/// 1つの作品を見張る。捨てるとスレッドも終わる
pub struct Worker {
    view: Sender<(u32, f32)>,
    updates: Receiver<Update>,
}

impl Worker {
    /// `wake` は、知らせが届いたことを画面に伝える
    pub fn new(root: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (view, views) = channel();
        let (sender, updates) = channel();
        std::thread::spawn(move || run(Loader::new(root), &views, &sender, wake));
        Self { view, updates }
    }

    /// 見ているページと、必要な解像度を伝える
    pub fn look_at(&self, page: u32, dpi: f32) {
        let _ = self.view.send((page, dpi));
    }

    pub fn updates(&self) -> impl Iterator<Item = Update> {
        self.updates.try_iter()
    }
}

fn run(mut loader: Loader, views: &Receiver<(u32, f32)>, updates: &Sender<Update>, wake: impl Fn()) {
    let mut scanned: Option<Instant> = None;
    loop {
        let wait = match scanned {
            Some(at) if !loader.busy() => INTERVAL.saturating_sub(at.elapsed()),
            _ => Duration::ZERO,
        };
        match views.recv_timeout(wait) {
            Ok(view) => {
                // たまっていたら、最後のものだけを使う
                let (page, dpi) = views.try_iter().last().unwrap_or(view);
                loader.look_at(page, dpi);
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
