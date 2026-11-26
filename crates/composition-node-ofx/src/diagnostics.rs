use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

const MAX_EVENTS: usize = 1800;
static ENABLED: AtomicBool = AtomicBool::new(false);
static EVENTS: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

fn events() -> &'static Mutex<VecDeque<String>> {
    EVENTS.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Release);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub fn take_events() -> Vec<String> {
    let mut messages = events().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    messages.drain(..).collect()
}

pub fn clear() {
    events().lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
}

pub(crate) fn record(message: impl FnOnce() -> String) {
    if !enabled() { return; }
    let mut messages = events().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if messages.len() >= MAX_EVENTS { messages.pop_front(); }
    messages.push_back(message());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_is_opt_in_and_bounded() {
        clear();
        set_enabled(false);
        record(|| "disabled".into());
        assert!(take_events().is_empty());
        set_enabled(true);
        for index in 0..MAX_EVENTS + 2 { record(|| format!("event {index}")); }
        let captured = take_events();
        assert_eq!(captured.len(), MAX_EVENTS);
        assert_eq!(captured.first().map(String::as_str), Some("event 2"));
        assert!(take_events().is_empty());
        set_enabled(false);
    }
}
