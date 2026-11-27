use composition_node_api::Region;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

type Job = Box<dyn FnOnce() + Send + 'static>;
thread_local! { static IN_POOL: Cell<bool> = const { Cell::new(false) }; }
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
const RESULT_BYTES: u64 = 64 * 1024 * 1024;
static RESERVED: Mutex<(usize, u64)> = Mutex::new((0, 0));

struct Permit(u64);
impl Permit {
    fn try_acquire(bytes: u64, limit: usize) -> Option<Self> {
        let mut state = RESERVED.lock().unwrap_or_else(|e| e.into_inner());
        if state.0 >= limit || (state.0 != 0 && state.1.saturating_add(bytes) > RESULT_BYTES) { return None; }
        state.0 += 1;
        state.1 += bytes;
        Some(Self(bytes))
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut state = RESERVED.lock().unwrap_or_else(|e| e.into_inner());
        state.0 -= 1;
        state.1 -= self.0;
    }
}

struct Pool { sender: mpsc::SyncSender<Job>, workers: usize }

fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 32);
        let (sender, receiver) = mpsc::sync_channel::<Job>(workers);
        let receiver = Arc::new(Mutex::new(receiver));
        for index in 0..workers {
            let receiver = Arc::clone(&receiver);
            std::thread::Builder::new().name(format!("craft-roi-{index}")).spawn(move || {
                IN_POOL.with(|flag| flag.set(true));
                loop {
                    let job = receiver.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(job) = job else { break; };
                    let active = ACTIVE.fetch_add(1, Ordering::AcqRel) + 1;
                    PEAK.fetch_max(active, Ordering::Relaxed);
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                    ACTIVE.fetch_sub(1, Ordering::AcqRel);
                }
            }).expect("unable to create compositor ROI worker");
        }
        Pool { sender, workers }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedulerStats {
    pub capacity: usize,
    pub active: usize,
    pub peak: usize,
    pub in_flight: usize,
    pub reserved_pixel_bytes: u64,
}

pub fn scheduler_stats() -> SchedulerStats {
    let (in_flight, reserved_pixel_bytes) = *RESERVED.lock().unwrap_or_else(|e| e.into_inner());
    SchedulerStats { capacity: pool().workers, active: ACTIVE.load(Ordering::Acquire), peak: PEAK.load(Ordering::Acquire), in_flight, reserved_pixel_bytes }
}

struct CancelOnDrop(Arc<AtomicBool>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) { self.0.store(true, Ordering::Release); }
}

pub(crate) fn bands<T, C, E, F>(region: Region, rows: u32, workers: usize, cancelled: C, compute: F, mut emit: E) -> Result<(), String>
where T: Send + 'static, C: Fn() -> bool, E: FnMut(Region, T) -> Result<(), String>, F: Fn(Region) -> Result<T, String> + Send + Sync + 'static {
    if rows == 0 || region.width == 0 || region.height == 0 { return Err("invalid ROI band dimensions".into()); }
    let end = region.y.checked_add(region.height).ok_or("ROI band overflow")?;
    let mut next = region.y;
    if IN_POOL.with(Cell::get) {
        while next < end {
            if cancelled() { return Err("render cancelled".into()); }
            let height = rows.min(end - next);
            let band = Region { y: next, height, ..region };
            next += height;
            let result = compute(band)?;
            if cancelled() { return Err("render cancelled".into()); }
            emit(band, result)?;
        }
        return Ok(());
    }
    let pool = pool();
    let bytes = u64::from(region.width) * u64::from(rows.min(region.height)) * 16;
    let memory_window = (RESULT_BYTES / bytes).max(1) as usize;
    let window = workers.max(1).min(pool.workers).min(memory_window);
    let compute = Arc::new(compute);
    let stop = Arc::new(AtomicBool::new(false));
    let _cancel = CancelOnDrop(Arc::clone(&stop));
    let (tx, rx) = mpsc::channel();
    let mut active = 0usize;
    let mut ready: BTreeMap<u32, (Region, T, Permit)> = BTreeMap::new();
    let mut expected = region.y;
    while expected < end {
        if cancelled() { return Err("render cancelled".into()); }
        while active < window && active + ready.len() < window * 2 && next < end {
            let height = rows.min(end - next);
            let band = Region { y: next, height, ..region };
            let bytes = u64::from(band.width) * u64::from(band.height) * 16;
            let Some(permit) = Permit::try_acquire(bytes, pool.workers * 2) else { break; };
            next += height;
            let tx = tx.clone();
            let compute = Arc::clone(&compute);
            let stop = Arc::clone(&stop);
            let mut job: Job = Box::new(move || {
                if stop.load(Ordering::Acquire) { return; }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| compute(band))).unwrap_or_else(|_| Err("ROI worker panicked".into()));
                if !stop.load(Ordering::Acquire) { let _ = tx.send((band, result, permit)); }
            });
            loop {
                if cancelled() { return Err("render cancelled".into()); }
                match pool.sender.try_send(job) {
                    Ok(()) => break,
                    Err(mpsc::TrySendError::Full(returned)) => { job = returned; std::thread::sleep(Duration::from_millis(1)); }
                    Err(mpsc::TrySendError::Disconnected(_)) => return Err("ROI worker pool disconnected".into()),
                }
            }
            active += 1;
        }
        if let Some((band, result, _permit)) = ready.remove(&expected) {
            if cancelled() { return Err("render cancelled".into()); }
            emit(band, result)?;
            expected += band.height;
            continue;
        }
        if active == 0 {
            if next == end { return Err("ROI scheduler lost a band".into()); }
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok((band, result, permit)) => {
                active -= 1;
                ready.insert(band.y, (band, result?, permit));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {},
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("ROI worker pool disconnected".into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_bands_preserve_origin_and_use_multiple_workers() {
        let live = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let (a, b) = (live.clone(), peak.clone());
        let mut ys = Vec::new();
        bands(Region { x: 7, y: 5, width: 13, height: 17 }, 2, 4, || false, move |r| {
            let n = a.fetch_add(1, Ordering::AcqRel) + 1;
            b.fetch_max(n, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(20));
            a.fetch_sub(1, Ordering::AcqRel);
            Ok(r)
        }, |r, result| { assert_eq!(r, result); ys.push((r.y, r.height)); Ok(()) }).unwrap();
        assert_eq!(ys, vec![(5,2),(7,2),(9,2),(11,2),(13,2),(15,2),(17,2),(19,2),(21,1)]);
        assert!(peak.load(Ordering::Acquire) <= 4);
        if pool().workers > 1 { assert!(peak.load(Ordering::Acquire) > 1); }
    }
    #[test]
    fn cancellation_stops_delivery() {
        let cancelled = AtomicBool::new(false);
        let mut count = 0;
        let result = bands(Region { x: 0, y: 0, width: 1, height: 16 }, 1, 4, || cancelled.load(Ordering::Acquire), Ok, |_, _| {
            count += 1;
            cancelled.store(true, Ordering::Release);
            Ok(())
        });
        assert_eq!(result.unwrap_err(), "render cancelled");
        assert_eq!(count, 1);
    }
}
