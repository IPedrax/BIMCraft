//! The host's trusted clock: a non-decreasing effective time for plugins, kept against moving the system clock back.
//!
//! The effective time is the greatest of: the system clock, the process's monotonic clock anchored at the last effective
//! point, and the persisted high-water mark in `<config>/clock.json`. Moving the system clock forward moves it forward;
//! moving it back leaves it advancing from the monotonic clock and never below the saved mark. When the platform also
//! gives a boot id and a monotonic uptime, a restart in the same boot adds the uptime that passed while the app was closed.
//! The mark is written atomically, at most every 30 seconds while it grows and on drop. A configuration folder that can't
//! be written sets `trusted_clock` to false with one warning; inside the process the time still doesn't go back.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use serde_json::{Value, json};

use crate::Log;
use crate::host_identity::write_atomic;

/// The file the high-water mark is kept in, in the user's BIMCraft configuration folder.
pub const CLOCK_FILE: &str = "clock.json";
/// The most the mark file may be, bytes.
const MAX_CLOCK_FILE: u64 = 4 << 10;
/// How often the high-water mark is written while it grows.
const SAVE_INTERVAL_MS: u64 = 30_000;

/// What the platform knows of this boot: an id of the boot and its monotonic uptime, seconds.
#[derive(Clone, Debug)]
struct BootSample {
    boot_id: String,
    uptime_s: f64,
}

/// The observable time sources: the real ones, or a test's own.
struct Sources {
    system_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
    monotonic_ms: Arc<dyn Fn() -> u64 + Send + Sync>,
    boot: Arc<dyn Fn() -> Option<BootSample> + Send + Sync>,
}

impl Sources {
    fn real() -> Sources {
        Sources {
            system_ms: Arc::new(|| jiff::Timestamp::now().as_millisecond()),
            monotonic_ms: Arc::new(process_monotonic_ms),
            boot: Arc::new(platform_boot),
        }
    }
}

struct ClockState {
    high_water_ms: i64,
    persisted_ms: i64,
    anchor_ms: i64,
    anchor_mono: u64,
    last_save_mono: u64,
    last_mono: u64,
    trusted: bool,
    warned: bool,
}

/// The host's trusted clock. Shared by every call of a `Plugins` value, so time never goes back between calls.
pub struct TrustedClock {
    config: Option<PathBuf>,
    log: Arc<Log>,
    sources: Sources,
    state: Mutex<ClockState>,
    save_interval_ms: u64,
}

impl TrustedClock {
    /// Loads the saved high-water mark from `config` (creating one if needed) and checks that it can be written.
    pub fn load(config: Option<&Path>, log: Arc<Log>) -> TrustedClock {
        Self::with_sources(config, log, Sources::real(), SAVE_INTERVAL_MS, true)
    }

    /// A clock for a call with no configured host: monotonic in this session, never trusted on disk, no warning.
    pub(crate) fn session(log: Arc<Log>) -> TrustedClock {
        Self::with_sources(None, log, Sources::real(), SAVE_INTERVAL_MS, false)
    }

    fn with_sources(
        config: Option<&Path>,
        log: Arc<Log>,
        sources: Sources,
        save_interval_ms: u64,
        warn_missing_config: bool,
    ) -> TrustedClock {
        let mono = (sources.monotonic_ms)();
        let sys = (sources.system_ms)().max(0);
        let boot = (sources.boot)();
        let saved = config.and_then(read_clock);
        let mut high_water = sys;
        if let Some(saved) = saved {
            let mut saved_hw = saved.high_water_ms;
            if let (Some(now_boot), Some(prev_boot)) = (&boot, &saved.boot)
                && now_boot.boot_id == prev_boot.boot_id
                && now_boot.uptime_s.is_finite()
                && prev_boot.uptime_s.is_finite()
                && now_boot.uptime_s >= prev_boot.uptime_s
            {
                let delta_ms = ((now_boot.uptime_s - prev_boot.uptime_s) * 1000.0).floor();
                if delta_ms.is_finite() && delta_ms > 0.0 {
                    let add = if delta_ms >= i64::MAX as f64 { i64::MAX } else { delta_ms as i64 };
                    saved_hw = saved_hw.saturating_add(add);
                }
            }
            high_water = high_water.max(saved_hw);
        }
        let clock = TrustedClock {
            config: config.map(Path::to_path_buf),
            log,
            sources,
            state: Mutex::new(ClockState {
                high_water_ms: high_water,
                persisted_ms: i64::MIN,
                anchor_ms: high_water,
                anchor_mono: mono,
                last_save_mono: mono,
                last_mono: mono,
                trusted: false,
                warned: !warn_missing_config,
            }),
            save_interval_ms,
        };
        {
            let mut st = clock.lock();
            if clock.config.is_some() {
                clock.persist(&mut st);
            } else if warn_missing_config {
                clock.warn(&mut st);
            }
        }
        clock
    }

    /// Whether the high-water mark is kept across restarts (`trusted_clock` in `bimcraft.info`).
    pub fn is_trusted(&self) -> bool {
        self.lock().trusted
    }

    /// The effective time now, as `bimcraft.info`'s `now`: integer Unix seconds, local text and the raw monotonic
    /// milliseconds of the process.
    pub fn now_json(&self) -> Value {
        let mono = (self.sources.monotonic_ms)();
        let mut st = self.lock();
        let mono = mono.max(st.last_mono);
        st.last_mono = mono;
        let ms = self.advance(&mut st, mono);
        let unix = ms.div_euclid(1000);
        json!({
            "unix": unix,
            "text": format_time(ms),
            "monotonic_ms": mono,
        })
    }

    /// The effective time in whole Unix seconds, for a failure record's `at`.
    pub(crate) fn unix_seconds(&self) -> i64 {
        let mono = (self.sources.monotonic_ms)();
        let mut st = self.lock();
        let mono = mono.max(st.last_mono);
        st.last_mono = mono;
        self.advance(&mut st, mono).div_euclid(1000)
    }

    /// The effective time in milliseconds, updating the high-water mark and saving it when it has grown and the
    /// interval has passed.
    fn advance(&self, st: &mut ClockState, mono: u64) -> i64 {
        let sys = (self.sources.system_ms)().max(0);
        let elapsed = i64::try_from(mono.saturating_sub(st.anchor_mono)).unwrap_or(i64::MAX);
        let mono_ms = st.anchor_ms.saturating_add(elapsed);
        let candidate = sys.max(mono_ms).max(st.high_water_ms);
        if candidate > mono_ms {
            st.anchor_ms = candidate;
            st.anchor_mono = mono;
        }
        if candidate > st.high_water_ms {
            st.high_water_ms = candidate;
        }
        if st.high_water_ms > st.persisted_ms && mono.saturating_sub(st.last_save_mono) >= self.save_interval_ms {
            st.last_save_mono = mono;
            self.persist(st);
        }
        st.high_water_ms
    }

    fn persist(&self, st: &mut ClockState) -> bool {
        let Some(config) = &self.config else {
            st.trusted = false;
            return false;
        };
        let boot = (self.sources.boot)();
        match write_clock(config, st.high_water_ms, boot.as_ref()) {
            Ok(()) => {
                st.persisted_ms = st.high_water_ms;
                st.trusted = true;
                true
            }
            Err(_) => {
                st.trusted = false;
                self.warn(st);
                false
            }
        }
    }

    fn warn(&self, st: &mut ClockState) {
        if !st.warned {
            st.warned = true;
            self.log.note(
                "host",
                crate::Level::Warning,
                "the clock's high-water mark can't be stored in clock.json: time protection is limited to this session",
            );
        }
    }

    fn lock(&self) -> MutexGuard<'_, ClockState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for TrustedClock {
    fn drop(&mut self) {
        let mono = (self.sources.monotonic_ms)();
        let mut st = self.lock();
        if st.high_water_ms > st.persisted_ms {
            st.last_save_mono = mono;
            self.persist(&mut st);
        }
    }
}

fn format_time(ms: i64) -> String {
    let Ok(ts) = jiff::Timestamp::from_millisecond(ms) else { return String::new() };
    ts.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// The process's monotonic clock, milliseconds since the first call in this process. It never depends on the system clock.
fn process_monotonic_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

struct SavedClock {
    high_water_ms: i64,
    boot: Option<SavedBoot>,
}

struct SavedBoot {
    boot_id: String,
    uptime_s: f64,
}

fn clock_path(config: &Path) -> PathBuf {
    config.join(CLOCK_FILE)
}

fn read_clock(config: &Path) -> Option<SavedClock> {
    let path = clock_path(config);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CLOCK_FILE {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    if value.get("v").and_then(Value::as_u64) != Some(1) {
        return None;
    }
    let high_water_ms = value.get("high_water_unix_ms").and_then(Value::as_i64)?;
    if high_water_ms < 0 {
        return None;
    }
    let boot = match (value.get("boot_id").and_then(Value::as_str), value.get("uptime_s").and_then(Value::as_f64)) {
        (Some(boot_id), Some(uptime_s)) if !boot_id.is_empty() && uptime_s.is_finite() && uptime_s >= 0.0 => {
            Some(SavedBoot { boot_id: boot_id.to_string(), uptime_s })
        }
        _ => None,
    };
    Some(SavedClock { high_water_ms, boot })
}

fn write_clock(config: &Path, high_water_ms: i64, boot: Option<&BootSample>) -> std::io::Result<()> {
    let mut value = json!({"v": 1, "high_water_unix_ms": high_water_ms});
    if let Some(boot) = boot
        && !boot.boot_id.is_empty()
        && boot.uptime_s.is_finite()
        && boot.uptime_s >= 0.0
        && let Some(object) = value.as_object_mut()
    {
        object.insert("boot_id".to_string(), Value::String(boot.boot_id.clone()));
        object.insert("uptime_s".to_string(), json!(boot.uptime_s));
    }
    let text = serde_json::to_string(&value).map_err(std::io::Error::other)?;
    std::fs::create_dir_all(config)?;
    write_atomic(&clock_path(config), text.as_bytes())
}

#[cfg(target_os = "linux")]
fn platform_boot() -> Option<BootSample> {
    let boot_id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let boot_id = boot_id.trim().to_string();
    if boot_id.is_empty() {
        return None;
    }
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    let uptime_s = uptime.split_whitespace().next()?.parse::<f64>().ok()?;
    if !uptime_s.is_finite() || uptime_s < 0.0 {
        return None;
    }
    Some(BootSample { boot_id, uptime_s })
}

#[cfg(not(target_os = "linux"))]
fn platform_boot() -> Option<BootSample> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    struct FakeTime {
        system_ms: Arc<Mutex<i64>>,
        mono_ms: Arc<Mutex<u64>>,
        boot: Arc<Mutex<Option<BootSample>>>,
    }

    impl FakeTime {
        fn new(system_ms: i64) -> FakeTime {
            FakeTime {
                system_ms: Arc::new(Mutex::new(system_ms)),
                mono_ms: Arc::new(Mutex::new(0)),
                boot: Arc::new(Mutex::new(Some(BootSample { boot_id: "boot-a".to_string(), uptime_s: 100.0 }))),
            }
        }

        fn sources(&self) -> Sources {
            let system_ms = Arc::clone(&self.system_ms);
            let mono_ms = Arc::clone(&self.mono_ms);
            let boot = Arc::clone(&self.boot);
            Sources {
                system_ms: Arc::new(move || *system_ms.lock().unwrap_or_else(|p| p.into_inner())),
                monotonic_ms: Arc::new(move || *mono_ms.lock().unwrap_or_else(|p| p.into_inner())),
                boot: Arc::new(move || boot.lock().unwrap_or_else(|p| p.into_inner()).clone()),
            }
        }

        fn set_system(&self, ms: i64) {
            *self.system_ms.lock().unwrap_or_else(|p| p.into_inner()) = ms;
        }

        fn set_mono(&self, ms: u64) {
            *self.mono_ms.lock().unwrap_or_else(|p| p.into_inner()) = ms;
        }

        fn set_boot(&self, boot: Option<BootSample>) {
            *self.boot.lock().unwrap_or_else(|p| p.into_inner()) = boot;
        }
    }

    fn clock(config: &Path, fake: &FakeTime, log: &Arc<Log>) -> TrustedClock {
        TrustedClock::with_sources(Some(config), Arc::clone(log), fake.sources(), SAVE_INTERVAL_MS, true)
    }

    const START_MS: i64 = 1_766_160_131_000;

    #[test]
    fn now_is_integer_unix_time_local_text_and_non_decreasing_monotonic_ms() {
        let scratch = Scratch::new("clock-basic");
        let fake = FakeTime::new(START_MS);
        let log = Arc::new(Log::new());
        let clock = clock(&scratch.0, &fake, &log);
        assert!(clock.is_trusted());
        let first = clock.now_json();
        assert_eq!(first["unix"], json!(START_MS / 1000));
        assert_eq!(first["monotonic_ms"], json!(0));
        let text = first["text"].as_str().unwrap();
        assert_eq!(text.len(), 19, "{text}");
        let expected = jiff::Timestamp::from_millisecond(START_MS).unwrap().to_zoned_datetime(jiff::tz::TimeZone::system());
        assert_eq!(text, expected.strftime("%Y-%m-%d %H:%M:%S").to_string());
        fake.set_mono(1250);
        let second = clock.now_json();
        assert_eq!(second["unix"], json!((START_MS + 1250) / 1000));
        assert_eq!(second["monotonic_ms"], json!(1250));
        assert!(second["unix"].as_i64().unwrap() >= first["unix"].as_i64().unwrap());
        assert!(log.entries().is_empty(), "{:?}", log.entries());
        let file: Value = serde_json::from_str(&std::fs::read_to_string(scratch.0.join(CLOCK_FILE)).unwrap()).unwrap();
        assert_eq!(file["v"], json!(1));
        assert_eq!(file["high_water_unix_ms"], json!(START_MS));
        assert_eq!(file["boot_id"], json!("boot-a"));
    }

    #[test]
    fn moving_the_system_clock_back_a_day_keeps_time_moving_from_the_monotonic_source() {
        let scratch = Scratch::new("clock-back");
        let fake = FakeTime::new(START_MS);
        let log = Arc::new(Log::new());
        let clock = clock(&scratch.0, &fake, &log);
        assert_eq!(clock.now_json()["unix"], json!(START_MS / 1000));
        fake.set_system(START_MS - 86_400_000);
        fake.set_mono(5_000);
        let back = clock.now_json();
        assert_eq!(back["unix"], json!((START_MS + 5_000) / 1000), "time kept going from the high-water mark");
        fake.set_mono(6_000);
        assert_eq!(clock.now_json()["unix"], json!((START_MS + 6_000) / 1000));
    }

    #[test]
    fn moving_the_system_clock_forward_follows_it_and_moving_back_does_not_undo_it() {
        let scratch = Scratch::new("clock-forward");
        let fake = FakeTime::new(START_MS);
        let log = Arc::new(Log::new());
        let clock = clock(&scratch.0, &fake, &log);
        assert_eq!(clock.now_json()["unix"], json!(START_MS / 1000));
        let forward = START_MS + 3_600_000;
        fake.set_system(forward);
        assert_eq!(clock.now_json()["unix"], json!(forward / 1000));
        fake.set_mono(2_000);
        assert_eq!(clock.now_json()["unix"], json!((forward + 2_000) / 1000));
        fake.set_system(START_MS);
        fake.set_mono(4_000);
        assert_eq!(clock.now_json()["unix"], json!((forward + 4_000) / 1000));
    }

    #[test]
    fn a_restart_after_moving_the_clock_back_starts_at_least_at_the_saved_mark() {
        let scratch = Scratch::new("clock-restart");
        let fake = FakeTime::new(START_MS);
        let log = Arc::new(Log::new());
        {
            let clock = clock(&scratch.0, &fake, &log);
            let _ = clock.now_json();
        }
        // The app was closed; the boot is another one and the system clock was moved back a day.
        let fake2 = FakeTime::new(START_MS - 86_400_000);
        fake2.set_boot(Some(BootSample { boot_id: "boot-b".to_string(), uptime_s: 10.0 }));
        let clock2 = clock(&scratch.0, &fake2, &log);
        let now = clock2.now_json();
        assert!(now["unix"].as_i64().unwrap() >= START_MS / 1000, "{now}");
        assert!(now["unix"].as_i64().unwrap() < START_MS / 1000 + 2, "a different boot adds no uptime: {now}");
    }

    #[test]
    fn the_same_boot_after_a_restart_adds_the_uptime_that_passed_while_closed() {
        let scratch = Scratch::new("clock-boot");
        let fake = FakeTime::new(START_MS);
        let log = Arc::new(Log::new());
        {
            let clock = clock(&scratch.0, &fake, &log);
            let _ = clock.now_json();
        }
        let fake2 = FakeTime::new(START_MS - 86_400_000);
        fake2.set_boot(Some(BootSample { boot_id: "boot-a".to_string(), uptime_s: 1_000.0 }));
        let clock2 = clock(&scratch.0, &fake2, &log);
        let now = clock2.now_json();
        assert_eq!(now["unix"], json!((START_MS + 900_000) / 1000), "900 s of uptime passed while closed: {now}");
    }

    #[test]
    fn a_read_only_config_sets_trusted_clock_false_with_one_warning_and_time_still_does_not_go_back() {
        let scratch = Scratch::new("clock-readonly");
        let blocked = scratch.0.join("blocked");
        std::fs::write(&blocked, b"not a folder").unwrap();
        let fake = FakeTime::new(START_MS);
        let log = Arc::new(Log::new());
        let clock = clock(&blocked, &fake, &log);
        assert!(!clock.is_trusted());
        let entries = log.entries();
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].level, crate::Level::Warning);
        let _ = clock.now_json();
        fake.set_system(START_MS - 86_400_000);
        fake.set_mono(3_000);
        let now = clock.now_json();
        assert_eq!(now["unix"], json!((START_MS + 3_000) / 1000), "{now}");
        assert_eq!(log.entries().len(), 1, "only one warning");
    }

    #[test]
    fn the_mark_is_saved_no_more_than_every_thirty_seconds_while_it_grows_and_on_drop() {
        let scratch = Scratch::new("clock-save");
        let fake = FakeTime::new(START_MS);
        let log = Arc::new(Log::new());
        let clock = clock(&scratch.0, &fake, &log);
        let _ = clock.now_json();
        fake.set_mono(10_000);
        let _ = clock.now_json();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(scratch.0.join(CLOCK_FILE)).unwrap()).unwrap();
        assert_eq!(saved["high_water_unix_ms"], json!(START_MS), "not yet 30 s");
        fake.set_mono(31_000);
        let _ = clock.now_json();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(scratch.0.join(CLOCK_FILE)).unwrap()).unwrap();
        assert_eq!(saved["high_water_unix_ms"], json!(START_MS + 31_000));
        fake.set_mono(32_000);
        let _ = clock.now_json();
        drop(clock);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(scratch.0.join(CLOCK_FILE)).unwrap()).unwrap();
        assert_eq!(saved["high_water_unix_ms"], json!(START_MS + 32_000), "saved on drop");
    }

    #[test]
    fn a_corrupt_clock_file_is_ignored_and_replaced() {
        let scratch = Scratch::new("clock-corrupt");
        std::fs::write(scratch.0.join(CLOCK_FILE), r#"{"v":1,"high_water_unix_ms":"bad"}"#).unwrap();
        let fake = FakeTime::new(START_MS);
        let log = Arc::new(Log::new());
        let clock = clock(&scratch.0, &fake, &log);
        assert!(clock.is_trusted());
        assert_eq!(clock.now_json()["unix"], json!(START_MS / 1000));
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(scratch.0.join(CLOCK_FILE)).unwrap()).unwrap();
        assert_eq!(saved["high_water_unix_ms"], json!(START_MS));
    }
}
