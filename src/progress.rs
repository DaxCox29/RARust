//! Progreso por bytes originales. Solo el coordinador emite eventos, en orden.
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Scan,
    Work,
    Done,
}

#[derive(Debug, Default, Clone)]
pub struct ProgressEvent {
    pub stage: Stage,
    pub done: u64,
    pub total: u64,
    /// Índice desde 1, o 0 cuando aún no se procesa un archivo.
    pub index: u64,
    pub files: u64,
    pub name: String,
}

#[derive(Default)]
pub struct Progress<'a> {
    notify: Option<&'a mut dyn FnMut(&ProgressEvent)>,
    event: ProgressEvent,
    before: u64,
    sent: Option<Instant>,
}

impl<'a> Progress<'a> {
    pub fn new(notify: &'a mut dyn FnMut(&ProgressEvent)) -> Self {
        Self {
            notify: Some(notify),
            ..Self::default()
        }
    }

    fn send(&mut self, force: bool) {
        let Some(notify) = &mut self.notify else {
            return;
        };
        let now = Instant::now();
        if !force
            && self
                .sent
                .is_some_and(|last| now.duration_since(last) < Duration::from_millis(90))
        {
            return;
        }
        self.sent = Some(now);
        notify(&self.event);
    }

    pub(crate) fn scan(&mut self, name: &str) {
        if self.notify.is_none() {
            return;
        }
        if self.event.stage != Stage::Scan {
            self.event = ProgressEvent::default();
            self.sent = None;
        }
        name.clone_into(&mut self.event.name);
        self.send(false);
    }

    pub(crate) fn begin(&mut self, total: u64, files: u64) {
        if self.notify.is_none() {
            return;
        }
        self.event = ProgressEvent {
            stage: Stage::Work,
            total,
            files,
            ..ProgressEvent::default()
        };
        self.before = 0;
        self.send(true);
    }

    pub(crate) fn file(&mut self, name: &str, index: u64, before: u64) {
        if self.notify.is_none() {
            return;
        }
        self.before = before;
        self.event.done = before;
        self.event.index = index;
        name.clone_into(&mut self.event.name);
        self.send(index == 1 || index == self.event.files);
    }

    pub(crate) fn advance(&mut self, bytes: u64) {
        if self.notify.is_none() {
            return;
        }
        // Una segunda pasada por una entrada puede repetir bytes ya procesados.
        let done = self.before.saturating_add(bytes).min(self.event.total);
        if done > self.event.done {
            self.event.done = done;
            self.send(false);
        }
    }

    pub(crate) fn finish(&mut self) {
        if self.notify.is_none() {
            return;
        }
        self.event.stage = Stage::Done;
        self.event.done = self.event.total;
        self.event.index = self.event.files;
        self.event.name.clear();
        self.send(true);
    }
}

#[test]
fn retry_does_not_count_the_same_bytes_twice() {
    let mut states = Vec::new();
    let mut save = |event: &ProgressEvent| states.push(event.clone());
    let mut progress = Progress::new(&mut save);
    progress.scan("carpeta");
    progress.begin(120, 2);
    progress.file("archivo", 1, 0);
    progress.advance(20);
    progress.file("archivo grande", 2, 20);
    progress.advance(65);
    progress.advance(2);
    assert_eq!(progress.event.done, 85);
    progress.advance(100);
    progress.finish();
    assert_eq!(states[0].stage, Stage::Scan);
    assert_eq!(states.last().unwrap().stage, Stage::Done);
    assert_eq!(states.last().unwrap().done, 120);
    assert!(states.windows(2).all(|s| s[0].done <= s[1].done));
}
