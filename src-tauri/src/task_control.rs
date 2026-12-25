//! One cancellation/pause token per interactive task invocation.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Scan,
    RuleTest,
    Duplicates,
    Execute,
}
pub struct Signals {
    kind: Kind,
    id: String,
    pub cancel: AtomicBool,
    pub pause: AtomicBool,
}
#[derive(Default, Clone)]
pub struct TaskSlot(Arc<Mutex<Option<Arc<Signals>>>>);
pub struct TaskGuard {
    slot: TaskSlot,
    busy: Arc<AtomicBool>,
    pub signals: Arc<Signals>,
}
impl TaskSlot {
    pub fn start(
        &self,
        busy: &Arc<AtomicBool>,
        kind: Kind,
        id: String,
    ) -> Result<TaskGuard, String> {
        if id.is_empty() || id.len() > 128 {
            return Err("任务标识无效".into());
        }
        let mut current = self.0.lock().map_err(|e| e.to_string())?;
        if current.is_some() || busy.swap(true, Ordering::SeqCst) {
            return Err("已有文件任务进行中，请稍后重试".into());
        }
        let signals = Arc::new(Signals {
            kind,
            id,
            cancel: AtomicBool::new(false),
            pause: AtomicBool::new(false),
        });
        *current = Some(signals.clone());
        Ok(TaskGuard {
            slot: self.clone(),
            busy: busy.clone(),
            signals,
        })
    }
    pub fn signal(&self, kind: Kind, id: &str, pause: bool) {
        if let Ok(current) = self.0.lock() {
            if let Some(task) = current.as_ref().filter(|t| t.kind == kind && t.id == id) {
                (if pause { &task.pause } else { &task.cancel }).store(true, Ordering::SeqCst);
            }
        }
    }
    pub fn cancel_all(&self) {
        if let Ok(current) = self.0.lock() {
            if let Some(task) = current.as_ref() {
                task.cancel.store(true, Ordering::SeqCst);
            }
        }
    }
    pub fn read_if_active<T>(
        &self,
        kind: Kind,
        id: &str,
        read: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        let current = self.0.lock().ok()?;
        current.as_ref().filter(|t| t.kind == kind && t.id == id)?;
        read()
    }
}
impl Drop for TaskGuard {
    fn drop(&mut self) {
        if let Ok(mut current) = self.slot.0.lock() {
            *current = None;
            self.busy.store(false, Ordering::SeqCst);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invocation_scoped_signals_and_single_release() {
        let slot = TaskSlot::default();
        let busy = Arc::new(AtomicBool::new(false));
        let a = slot.start(&busy, Kind::Scan, "a".into()).unwrap();
        assert!(slot.start(&busy, Kind::Execute, "b".into()).is_err());
        slot.signal(Kind::Duplicates, "a", false);
        slot.signal(Kind::Scan, "old", false);
        assert!(!a.signals.cancel.load(Ordering::SeqCst));
        assert_eq!(slot.read_if_active(Kind::Scan, "a", || Some(1)), Some(1));
        assert_eq!(slot.read_if_active(Kind::Scan, "old", || Some(2)), None);
        slot.signal(Kind::Scan, "a", false);
        assert!(a.signals.cancel.load(Ordering::SeqCst));
        drop(a);
        let b = slot.start(&busy, Kind::Execute, "b".into()).unwrap();
        slot.signal(Kind::Scan, "a", false);
        slot.signal(Kind::Execute, "a", true);
        assert!(!b.signals.cancel.load(Ordering::SeqCst));
        assert!(!b.signals.pause.load(Ordering::SeqCst));
        slot.signal(Kind::Execute, "b", true);
        assert!(b.signals.pause.load(Ordering::SeqCst));
        assert!(busy.load(Ordering::SeqCst));
        slot.cancel_all();
        assert!(b.signals.cancel.load(Ordering::SeqCst));
        drop(b);
        assert!(!busy.load(Ordering::SeqCst));
    }
}
