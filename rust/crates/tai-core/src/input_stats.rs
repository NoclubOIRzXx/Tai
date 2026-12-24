//! Local keyboard and mouse statistics.
//!
//! This module only stores counts. It never receives text, key sequences or window
//! titles: the Windows collector counts physical keys and mouse events in memory,
//! then hands small aggregate batches to [`InputStore`].

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local, NaiveDate, TimeZone, Timelike};
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use serde::Serialize;

const SCHEMA_VERSION: i32 = 1;
const WHEEL_UNIT: i32 = 120;

// Virtual-key values used by the pure tracker. Keeping them here makes the
// counting rules testable without starting a window or touching real input.
const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;
const VK_ESCAPE: u16 = 0x1B;
const VK_LWIN: u16 = 0x5B;
const VK_RWIN: u16 = 0x5C;
/// Not a Windows virtual-key code: our marker for the extended (numpad) Enter,
/// which Raw Input otherwise reports with the same VK as the main Enter.
pub const VK_NUMPAD_ENTER: u16 = 0x100;
const VK_LSHIFT: u16 = 0xA0;
const VK_RSHIFT: u16 = 0xA1;
const VK_LCONTROL: u16 = 0xA2;
const VK_RCONTROL: u16 = 0xA3;
const VK_LMENU: u16 = 0xA4;
const VK_RMENU: u16 = 0xA5;
const VK_TAB: u16 = 0x09;
const VK_F4: u16 = 0x73;

const MOD_CTRL: u8 = 1;
const MOD_ALT: u8 = 2;
const MOD_SHIFT: u8 = 4;
const MOD_WIN: u8 = 8;
// Combined modifiers need their own constants: `|` inside a match pattern is
// an or-pattern, not a bitwise OR.
const MOD_CTRL_SHIFT: u8 = MOD_CTRL | MOD_SHIFT;
const MOD_WIN_SHIFT: u8 = MOD_WIN | MOD_SHIFT;

const KEY_A: u16 = b'A' as u16;
const KEY_C: u16 = b'C' as u16;
const KEY_D: u16 = b'D' as u16;
const KEY_E: u16 = b'E' as u16;
const KEY_F: u16 = b'F' as u16;
const KEY_H: u16 = b'H' as u16;
const KEY_L: u16 = b'L' as u16;
const KEY_N: u16 = b'N' as u16;
const KEY_O: u16 = b'O' as u16;
const KEY_P: u16 = b'P' as u16;
const KEY_R: u16 = b'R' as u16;
const KEY_S: u16 = b'S' as u16;
const KEY_T: u16 = b'T' as u16;
const KEY_V: u16 = b'V' as u16;
const KEY_W: u16 = b'W' as u16;
const KEY_X: u16 = b'X' as u16;
const KEY_Y: u16 = b'Y' as u16;
const KEY_Z: u16 = b'Z' as u16;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct MinuteCount {
    keys: i64,
    lclick: i64,
    rclick: i64,
    mclick: i64,
    xclick: i64,
    scroll: i64,
    mouse_mm: i64,
}

impl std::ops::AddAssign for MinuteCount {
    fn add_assign(&mut self, rhs: Self) {
        self.keys += rhs.keys;
        self.lclick += rhs.lclick;
        self.rclick += rhs.rclick;
        self.mclick += rhs.mclick;
        self.xclick += rhs.xclick;
        self.scroll += rhs.scroll;
        self.mouse_mm += rhs.mouse_mm;
    }
}

/// A small, mergeable set of pending aggregates. Nothing in here identifies a key
/// press beyond its virtual-key code; order and timing within a minute are lost.
#[derive(Debug, Default)]
pub struct InputBatch {
    minutes: BTreeMap<i64, MinuteCount>,
    keys: HashMap<i64, BTreeMap<u16, i64>>,
    shortcuts: HashMap<String, BTreeMap<String, i64>>,
}

impl InputBatch {
    pub fn is_empty(&self) -> bool {
        self.minutes.values().all(|m| *m == MinuteCount::default())
            && self.keys.values().all(BTreeMap::is_empty)
            && self.shortcuts.values().all(BTreeMap::is_empty)
    }

    fn merge(&mut self, other: Self) {
        for (ts, count) in other.minutes {
            *self.minutes.entry(ts).or_default() += count;
        }
        for (hour, keys) in other.keys {
            let dst = self.keys.entry(hour).or_default();
            for (vk, count) in keys {
                *dst.entry(vk).or_default() += count;
            }
        }
        for (day, shortcuts) in other.shortcuts {
            let dst = self.shortcuts.entry(day).or_default();
            for (combo, count) in shortcuts {
                *dst.entry(combo).or_default() += count;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickButton {
    Left,
    Right,
    Middle,
    Other,
}

/// The exact modifier set required by a shortcut. Extra modifiers on either side
/// do not match, so Ctrl+Shift+C is not misreported as Ctrl+C.
fn shortcut_name(vk: u16, modifiers: u8) -> Option<&'static str> {
    match (modifiers, vk) {
        (MOD_CTRL, KEY_C) => Some("Ctrl+C"),
        (MOD_CTRL, KEY_V) => Some("Ctrl+V"),
        (MOD_CTRL, KEY_X) => Some("Ctrl+X"),
        (MOD_CTRL, KEY_Z) => Some("Ctrl+Z"),
        (MOD_CTRL, KEY_Y) => Some("Ctrl+Y"),
        (MOD_CTRL, KEY_A) => Some("Ctrl+A"),
        (MOD_CTRL, KEY_S) => Some("Ctrl+S"),
        (MOD_CTRL, KEY_F) => Some("Ctrl+F"),
        (MOD_CTRL, KEY_H) => Some("Ctrl+H"),
        (MOD_CTRL, KEY_P) => Some("Ctrl+P"),
        (MOD_CTRL, KEY_N) => Some("Ctrl+N"),
        (MOD_CTRL, KEY_O) => Some("Ctrl+O"),
        (MOD_CTRL, KEY_W) => Some("Ctrl+W"),
        (MOD_CTRL, KEY_T) => Some("Ctrl+T"),
        (MOD_CTRL, KEY_R) => Some("Ctrl+R"),
        (MOD_CTRL, KEY_L) => Some("Ctrl+L"),
        (MOD_CTRL, KEY_D) => Some("Ctrl+D"),
        (MOD_CTRL, VK_TAB) => Some("Ctrl+Tab"),
        (MOD_CTRL_SHIFT, KEY_T) => Some("Ctrl+Shift+T"),
        (MOD_CTRL_SHIFT, KEY_N) => Some("Ctrl+Shift+N"),
        (MOD_CTRL_SHIFT, VK_TAB) => Some("Ctrl+Shift+Tab"),
        (MOD_CTRL_SHIFT, VK_ESCAPE) => Some("Ctrl+Shift+Esc"),
        (MOD_ALT, VK_TAB) => Some("Alt+Tab"),
        (MOD_ALT, VK_F4) => Some("Alt+F4"),
        (MOD_WIN, KEY_D) => Some("Win+D"),
        (MOD_WIN, KEY_E) => Some("Win+E"),
        (MOD_WIN, KEY_L) => Some("Win+L"),
        (MOD_WIN, KEY_R) => Some("Win+R"),
        (MOD_WIN, VK_TAB) => Some("Win+Tab"),
        (MOD_WIN_SHIFT, KEY_S) => Some("Win+Shift+S"),
        _ => None,
    }
}

#[inline]
fn minute_ts(now: &DateTime<Local>) -> i64 {
    now.timestamp().div_euclid(60) * 60
}

fn hour_ts(now: &DateTime<Local>) -> i64 {
    now.with_minute(0)
        .and_then(|t| t.with_second(0))
        .and_then(|t| t.with_nanosecond(0))
        .map(|t| t.timestamp())
        .unwrap_or_else(|| now.timestamp().div_euclid(3600) * 3600)
}

fn day_id(now: &DateTime<Local>) -> String {
    now.format("%Y-%m-%d").to_string()
}

fn is_modifier(vk: u16) -> bool {
    matches!(
        vk,
        VK_SHIFT
            | VK_CONTROL
            | VK_MENU
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
    )
}

/// Pure, testable counting engine. Time is passed in by the caller so it never
/// touches the clock, a database or the operating system itself.
#[derive(Debug)]
pub struct InputTracker {
    pending: InputBatch,
    down: [bool; VK_NUMPAD_ENTER as usize + 1],
    active: bool,
    wheel_vertical: i32,
    wheel_horizontal: i32,
    mouse_carry_mm: f64,
}

impl Default for InputTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl InputTracker {
    pub fn new() -> Self {
        Self {
            pending: InputBatch::default(),
            down: [false; VK_NUMPAD_ENTER as usize + 1],
            active: true,
            wheel_vertical: 0,
            wheel_horizontal: 0,
            mouse_carry_mm: 0.0,
        }
    }

    /// Paused input still updates held-key state (so resuming never counts a stale
    /// key), but does not change any pending totals.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    fn modifiers(&self) -> u8 {
        let mut mask = 0;
        if self.down[VK_LCONTROL as usize]
            || self.down[VK_RCONTROL as usize]
            || self.down[VK_CONTROL as usize]
        {
            mask |= MOD_CTRL;
        }
        if self.down[VK_LMENU as usize]
            || self.down[VK_RMENU as usize]
            || self.down[VK_MENU as usize]
        {
            mask |= MOD_ALT;
        }
        if self.down[VK_LSHIFT as usize]
            || self.down[VK_RSHIFT as usize]
            || self.down[VK_SHIFT as usize]
        {
            mask |= MOD_SHIFT;
        }
        if self.down[VK_LWIN as usize] || self.down[VK_RWIN as usize] {
            mask |= MOD_WIN;
        }
        mask
    }

    pub fn key_event(&mut self, vk: u16, pressed: bool, now: DateTime<Local>) {
        if vk == 0 || vk as usize >= self.down.len() || vk == 0xFF || vk == 0xE5 || vk == 0xE7 {
            return;
        }
        let idx = vk as usize;
        if !pressed {
            self.down[idx] = false;
            return;
        }
        let was_down = self.down[idx];
        self.down[idx] = true;
        // Holding a key produces a stream of make events. Only the first one counts.
        if was_down || !self.active {
            return;
        }

        self.pending
            .minutes
            .entry(minute_ts(&now))
            .or_default()
            .keys += 1;
        *self
            .pending
            .keys
            .entry(hour_ts(&now))
            .or_default()
            .entry(vk)
            .or_default() += 1;

        if !is_modifier(vk) {
            if let Some(combo) = shortcut_name(vk, self.modifiers()) {
                *self
                    .pending
                    .shortcuts
                    .entry(day_id(&now))
                    .or_default()
                    .entry(combo.to_string())
                    .or_default() += 1;
            }
        }
    }

    pub fn add_click(&mut self, button: ClickButton, now: DateTime<Local>) {
        if !self.active {
            return;
        }
        let minute = self.pending.minutes.entry(minute_ts(&now)).or_default();
        match button {
            ClickButton::Left => minute.lclick += 1,
            ClickButton::Right => minute.rclick += 1,
            ClickButton::Middle => minute.mclick += 1,
            ClickButton::Other => minute.xclick += 1,
        }
    }

    /// Raw wheel data is signed, often smaller than 120 on precision touchpads.
    /// Accumulate fractions and only turn a full notch into a count.
    pub fn add_scroll_delta(&mut self, raw_delta: i32, horizontal: bool, now: DateTime<Local>) {
        if !self.active || raw_delta == 0 {
            return;
        }
        let accumulator = if horizontal {
            &mut self.wheel_horizontal
        } else {
            &mut self.wheel_vertical
        };
        *accumulator = accumulator.saturating_add(raw_delta);
        let ticks = *accumulator / WHEEL_UNIT;
        *accumulator -= ticks * WHEEL_UNIT;
        if ticks != 0 {
            self.pending
                .minutes
                .entry(minute_ts(&now))
                .or_default()
                .scroll += i64::from(ticks.unsigned_abs());
        }
    }

    pub fn add_mouse_mm(&mut self, millimeters: f64, now: DateTime<Local>) {
        if !self.active || !millimeters.is_finite() || millimeters <= 0.0 {
            return;
        }
        self.mouse_carry_mm += millimeters;
        if self.mouse_carry_mm < 1.0 {
            return;
        }
        let whole = self.mouse_carry_mm.floor() as i64;
        self.mouse_carry_mm -= whole as f64;
        self.pending
            .minutes
            .entry(minute_ts(&now))
            .or_default()
            .mouse_mm += whole;
    }

    pub fn take_batch(&mut self) -> InputBatch {
        std::mem::take(&mut self.pending)
    }

    /// Put a batch back after a failed database write. It is merged (not
    /// overwritten) because more input may have arrived while the write ran.
    pub fn restore_batch(&mut self, batch: InputBatch) {
        self.pending.merge(batch);
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InputKeyCount {
    pub vk: u16,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutCount {
    pub combo: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InputDay {
    pub day: String,
    pub keys: i64,
    pub clicks: i64,
    pub scroll: i64,
    pub mouse_mm: i64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InputTotals {
    pub keys: i64,
    pub clicks: i64,
    pub scroll: i64,
    pub mouse_mm: i64,
    pub shortcuts: i64,
    pub lclick: i64,
    pub rclick: i64,
    pub mclick: i64,
    pub xclick: i64,
    pub active_days: i64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InputSummary {
    pub totals: InputTotals,
    /// Key counts in the selected period, most used first. `vk` is the Windows
    /// virtual-key code; the frontend maps it to a keycap/label.
    pub keys: Vec<InputKeyCount>,
    /// Only the curated list of common shortcuts is counted; modifiers alone are
    /// never shortcuts. Sorted by use for the selected period.
    pub shortcuts: Vec<ShortcutCount>,
    /// One row per active local day, ascending. Used for the daily trend.
    pub days: Vec<InputDay>,
    /// Key counts by local hour of day (24 entries) across the selected period.
    pub hours: Vec<i64>,
}

/// Durable aggregate store. Kept in its own SQLite file so Tai's existing
/// `data.db` schema and migrations are not involved.
pub struct InputStore {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl InputStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(3))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS input_minute (
                 minute_ts INTEGER PRIMARY KEY,
                 keys INTEGER NOT NULL DEFAULT 0,
                 lclick INTEGER NOT NULL DEFAULT 0,
                 rclick INTEGER NOT NULL DEFAULT 0,
                 mclick INTEGER NOT NULL DEFAULT 0,
                 xclick INTEGER NOT NULL DEFAULT 0,
                 scroll INTEGER NOT NULL DEFAULT 0,
                 mouse_mm INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS key_hour (
                 hour_ts INTEGER NOT NULL,
                 vk INTEGER NOT NULL,
                 count INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (hour_ts, vk)
             );
             CREATE TABLE IF NOT EXISTS shortcut_day (
                 day TEXT NOT NULL,
                 combo TEXT NOT NULL,
                 count INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (day, combo)
             );",
        )
        .context("prepare input.db")?;
        let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            bail!(
                "input.db has schema version {version}, newer than supported version {SCHEMA_VERSION}; refusing to touch it"
            );
        }
        if version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn record(&self, batch: &InputBatch) -> Result<()> {
        if batch.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut minute_stmt = tx.prepare(
                "INSERT INTO input_minute
                    (minute_ts, keys, lclick, rclick, mclick, xclick, scroll, mouse_mm)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(minute_ts) DO UPDATE SET
                    keys = keys + excluded.keys,
                    lclick = lclick + excluded.lclick,
                    rclick = rclick + excluded.rclick,
                    mclick = mclick + excluded.mclick,
                    xclick = xclick + excluded.xclick,
                    scroll = scroll + excluded.scroll,
                    mouse_mm = mouse_mm + excluded.mouse_mm",
            )?;
            for (ts, m) in &batch.minutes {
                minute_stmt.execute(params![
                    ts, m.keys, m.lclick, m.rclick, m.mclick, m.xclick, m.scroll, m.mouse_mm
                ])?;
            }
            let mut key_stmt = tx.prepare(
                "INSERT INTO key_hour (hour_ts, vk, count) VALUES (?1, ?2, ?3)
                 ON CONFLICT(hour_ts, vk) DO UPDATE SET count = count + excluded.count",
            )?;
            for (hour, keys) in &batch.keys {
                for (vk, count) in keys {
                    key_stmt.execute(params![hour, i64::from(*vk), count])?;
                }
            }
            let mut shortcut_stmt = tx.prepare(
                "INSERT INTO shortcut_day (day, combo, count) VALUES (?1, ?2, ?3)
                 ON CONFLICT(day, combo) DO UPDATE SET count = count + excluded.count",
            )?;
            for (day, shortcuts) in &batch.shortcuts {
                for (combo, count) in shortcuts {
                    shortcut_stmt.execute(params![day, combo, count])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Aggregate stats for the inclusive local-date range `[from, to]`.
    /// A subscription-style `from`/`to` in the future simply returns empty/zero
    /// values for the parts that have no rows yet.
    pub fn summary(&self, from: NaiveDate, to: NaiveDate) -> Result<InputSummary> {
        if from > to {
            bail!("input summary: start date is after end date");
        }
        let end = to
            .succ_opt()
            .context("input summary: end date is out of range")?;
        let start_dt = local_midnight(from)?;
        let end_dt = local_midnight(end)?;
        let from_ts = start_dt.timestamp();
        let to_ts = end_dt.timestamp();
        let from_day = from.format("%Y-%m-%d").to_string();
        let to_day = end.format("%Y-%m-%d").to_string();
        let conn = self.conn.lock();

        let mut totals: InputTotals = conn.query_row(
            "SELECT
                COALESCE(SUM(keys), 0), COALESCE(SUM(lclick), 0), COALESCE(SUM(rclick), 0),
                COALESCE(SUM(mclick), 0), COALESCE(SUM(xclick), 0), COALESCE(SUM(scroll), 0),
                COALESCE(SUM(mouse_mm), 0)
             FROM input_minute WHERE minute_ts >= ?1 AND minute_ts < ?2",
            params![from_ts, to_ts],
            |row| {
                Ok(InputTotals {
                    keys: row.get(0)?,
                    lclick: row.get(1)?,
                    rclick: row.get(2)?,
                    mclick: row.get(3)?,
                    xclick: row.get(4)?,
                    scroll: row.get(5)?,
                    mouse_mm: row.get(6)?,
                    ..InputTotals::default()
                })
            },
        )?;
        totals.clicks = totals.lclick + totals.rclick + totals.mclick + totals.xclick;

        let mut stmt = conn.prepare(
            "SELECT vk, SUM(count) AS n FROM key_hour
             WHERE hour_ts >= ?1 AND hour_ts < ?2
             GROUP BY vk ORDER BY n DESC, vk ASC",
        )?;
        let keys = stmt
            .query_map(params![from_ts, to_ts], |row| {
                Ok(InputKeyCount {
                    vk: row.get::<_, i64>(0)? as u16,
                    count: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);

        let mut stmt = conn.prepare(
            "SELECT combo, SUM(count) AS n FROM shortcut_day
             WHERE day >= ?1 AND day < ?2
             GROUP BY combo ORDER BY n DESC, combo ASC",
        )?;
        let shortcuts = stmt
            .query_map(params![from_day, to_day], |row| {
                Ok(ShortcutCount {
                    combo: row.get(0)?,
                    count: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        totals.shortcuts = shortcuts.iter().map(|s| s.count).sum();

        let mut stmt = conn.prepare(
            "SELECT
                strftime('%Y-%m-%d', minute_ts, 'unixepoch', 'localtime') AS day,
                SUM(keys), SUM(lclick) + SUM(rclick) + SUM(mclick) + SUM(xclick),
                SUM(scroll), SUM(mouse_mm)
             FROM input_minute WHERE minute_ts >= ?1 AND minute_ts < ?2
             GROUP BY day ORDER BY day ASC",
        )?;
        let days = stmt
            .query_map(params![from_ts, to_ts], |row| {
                Ok(InputDay {
                    day: row.get(0)?,
                    keys: row.get(1)?,
                    clicks: row.get(2)?,
                    scroll: row.get(3)?,
                    mouse_mm: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        totals.active_days = days.len() as i64;

        let mut hours = vec![0i64; 24];
        let mut stmt = conn.prepare(
            "SELECT CAST(strftime('%H', hour_ts, 'unixepoch', 'localtime') AS INTEGER), SUM(count)
             FROM key_hour WHERE hour_ts >= ?1 AND hour_ts < ?2 GROUP BY 1",
        )?;
        let rows = stmt.query_map(params![from_ts, to_ts], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (hour, count) = row?;
            if let Some(slot) = usize::try_from(hour).ok().and_then(|h| hours.get_mut(h)) {
                *slot = count;
            }
        }

        Ok(InputSummary {
            totals,
            keys,
            shortcuts,
            days,
            hours,
        })
    }
}

fn local_midnight(date: NaiveDate) -> Result<DateTime<Local>> {
    let naive = date
        .and_hms_opt(0, 0, 0)
        .context("input summary: invalid local midnight")?;
    Local
        .from_local_datetime(&naive)
        .earliest()
        .context("input summary: local midnight does not exist in this timezone")
}

/// Convenience wrapper for callers that already hold an `Arc<InputStore>`.
pub fn summary_for_range(
    store: &Arc<InputStore>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<InputSummary> {
    store.summary(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u32, minute: u32, second: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 12, 22, hour, minute, second)
            .single()
            .expect("valid local time")
    }

    #[test]
    fn repeat_and_shortcut_counting() {
        let mut tracker = InputTracker::new();
        let now = at(10, 35, 20);
        tracker.key_event(VK_LCONTROL, true, now);
        tracker.key_event(VK_LCONTROL, true, now);
        tracker.key_event(KEY_C, true, now);
        tracker.key_event(KEY_C, true, now);
        tracker.key_event(KEY_C, false, now);
        tracker.key_event(KEY_C, true, now);
        tracker.key_event(VK_LCONTROL, false, now);
        let batch = tracker.take_batch();
        let minute = batch.minutes.values().next().expect("one minute");
        assert_eq!(minute.keys, 3);
        let keys: Vec<(u16, i64)> = batch
            .keys
            .values()
            .flat_map(|m| m.iter().map(|(k, v)| (*k, *v)))
            .collect();
        assert_eq!(keys.iter().find(|(k, _)| *k == KEY_C).map(|x| x.1), Some(2));
        let shortcuts: Vec<(String, i64)> = batch
            .shortcuts
            .values()
            .flat_map(|m| m.iter().map(|(k, v)| (k.clone(), *v)))
            .collect();
        assert_eq!(shortcuts, vec![("Ctrl+C".to_string(), 2)]);
    }

    #[test]
    fn extra_modifier_is_not_matched_as_plain_shortcut() {
        let mut tracker = InputTracker::new();
        let now = at(10, 0, 0);
        tracker.key_event(VK_LCONTROL, true, now);
        tracker.key_event(VK_LSHIFT, true, now);
        tracker.key_event(KEY_C, true, now);
        tracker.key_event(KEY_C, false, now);
        tracker.key_event(VK_LSHIFT, false, now);
        tracker.key_event(VK_LCONTROL, false, now);
        let batch = tracker.take_batch();
        assert!(
            batch.shortcuts.is_empty(),
            "Ctrl+Shift+C must not count as Ctrl+C"
        );
        assert_eq!(batch.minutes.values().next().unwrap().keys, 3);
    }

    #[test]
    fn shifted_shortcuts_are_counted_separately() {
        let mut tracker = InputTracker::new();
        let now = at(10, 0, 0);
        tracker.key_event(VK_LCONTROL, true, now);
        tracker.key_event(VK_LSHIFT, true, now);
        tracker.key_event(KEY_T, true, now);
        tracker.key_event(KEY_T, false, now);
        tracker.key_event(VK_LSHIFT, false, now);
        tracker.key_event(VK_LCONTROL, false, now);
        let batch = tracker.take_batch();
        let shortcuts: Vec<(String, i64)> = batch
            .shortcuts
            .values()
            .flat_map(|m| m.iter().map(|(k, v)| (k.clone(), *v)))
            .collect();
        assert_eq!(shortcuts, vec![("Ctrl+Shift+T".to_string(), 1)]);
    }

    #[test]
    fn wheel_accumulates_fractional_deltas_and_ignores_direction() {
        let mut tracker = InputTracker::new();
        let now = at(10, 0, 0);
        tracker.add_scroll_delta(30, false, now);
        tracker.add_scroll_delta(90, false, now);
        tracker.add_scroll_delta(-120, false, now);
        tracker.add_scroll_delta(120, true, now);
        assert_eq!(
            tracker.take_batch().minutes.values().next().unwrap().scroll,
            3
        );
        let mut fresh = InputTracker::new();
        fresh.add_scroll_delta(60, false, now);
        assert!(fresh.take_batch().minutes.is_empty());
        fresh.add_scroll_delta(60, false, now);
        assert_eq!(
            fresh.take_batch().minutes.values().next().unwrap().scroll,
            1
        );
    }

    #[test]
    fn mouse_distance_keeps_fractional_carry_across_flush() {
        let mut tracker = InputTracker::new();
        let now = at(10, 0, 0);
        tracker.add_mouse_mm(0.6, now);
        tracker.add_mouse_mm(0.6, now);
        let mut total = 0;
        for m in tracker.take_batch().minutes.values() {
            total += m.mouse_mm;
        }
        assert_eq!(total, 1);
        tracker.add_mouse_mm(0.3, now);
        assert!(tracker.take_batch().minutes.is_empty());
        tracker.add_mouse_mm(0.8, now);
        assert_eq!(
            tracker
                .take_batch()
                .minutes
                .values()
                .next()
                .unwrap()
                .mouse_mm,
            1
        );
    }

    #[test]
    fn paused_input_is_not_counted_and_held_key_does_not_fire_on_resume() {
        let mut tracker = InputTracker::new();
        let now = at(10, 0, 0);
        tracker.set_active(false);
        tracker.key_event(KEY_A, true, now);
        tracker.key_event(KEY_A, true, now);
        tracker.add_click(ClickButton::Left, now);
        tracker.add_scroll_delta(120, false, now);
        tracker.add_mouse_mm(20.0, now);
        assert!(tracker.take_batch().minutes.is_empty());
        tracker.set_active(true);
        tracker.key_event(KEY_A, true, now); // still held: repeat, not a new press
        assert!(tracker.take_batch().minutes.is_empty());
        tracker.key_event(KEY_A, false, now);
        tracker.key_event(KEY_A, true, now);
        assert_eq!(
            tracker.take_batch().minutes.values().next().unwrap().keys,
            1
        );
    }

    #[test]
    fn store_roundtrip_upserts_and_summarizes() {
        let dir = tempfile::tempdir().unwrap();
        let store = InputStore::open(&dir.path().join("Data/input.db")).unwrap();
        let mut tracker = InputTracker::new();
        let morning = at(8, 10, 15);
        tracker.key_event(VK_LCONTROL, true, morning);
        tracker.key_event(KEY_V, true, morning);
        tracker.key_event(KEY_V, false, morning);
        tracker.key_event(VK_LCONTROL, false, morning);
        tracker.add_click(ClickButton::Left, morning);
        tracker.add_click(ClickButton::Middle, morning);
        tracker.add_scroll_delta(120, false, morning);
        tracker.add_scroll_delta(-240, false, morning);
        tracker.add_mouse_mm(15.8, morning);
        let first = tracker.take_batch();
        store.record(&first).unwrap();

        let evening = at(21, 40, 0);
        tracker.key_event(KEY_VK_FOR_TEST, true, evening);
        tracker.add_click(ClickButton::Right, evening);
        store.record(&tracker.take_batch()).unwrap();
        // Recording the same first batch again adds to the totals (upsert).
        store.record(&first).unwrap();

        let summary = store
            .summary(
                NaiveDate::from_ymd_opt(2026, 12, 22).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 22).unwrap(),
            )
            .unwrap();
        assert_eq!(summary.totals.keys, 5);
        assert_eq!(summary.totals.lclick, 2);
        assert_eq!(summary.totals.mclick, 2);
        assert_eq!(summary.totals.rclick, 1);
        assert_eq!(summary.totals.clicks, 5);
        assert_eq!(summary.totals.scroll, 6);
        assert_eq!(summary.totals.mouse_mm, 30);
        assert_eq!(summary.totals.shortcuts, 2);
        assert_eq!(summary.shortcuts.len(), 1);
        let ctrl_v = summary
            .shortcuts
            .iter()
            .find(|s| s.combo == "Ctrl+V")
            .unwrap();
        assert_eq!(ctrl_v.count, 2);
        assert_eq!(
            summary.keys.iter().find(|k| k.vk == KEY_V).unwrap().count,
            2
        );
        assert_eq!(summary.days.len(), 1);
        assert_eq!(summary.days[0].keys, 5);
        assert_eq!(summary.hours[8], 4);
        assert_eq!(summary.hours[21], 1);

        let other_day = store
            .summary(
                NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(),
            )
            .unwrap();
        assert_eq!(other_day.totals.keys, 0);
        assert!(other_day.days.is_empty());
        assert_eq!(other_day.hours.len(), 24);
    }

    #[test]
    fn numpad_enter_keeps_its_own_slot_and_release() {
        let mut tracker = InputTracker::new();
        let now = at(10, 0, 0);
        // Main Enter and extended Enter are independent physical keys: both can
        // be held at once and each release must clear only its own slot.
        tracker.key_event(0x0D, true, now);
        tracker.key_event(VK_NUMPAD_ENTER, true, now);
        tracker.key_event(0x0D, true, now);
        tracker.key_event(VK_NUMPAD_ENTER, true, now);
        tracker.key_event(VK_NUMPAD_ENTER, false, now);
        tracker.key_event(VK_NUMPAD_ENTER, true, now);
        let batch = tracker.take_batch();
        assert_eq!(batch.minutes.values().next().unwrap().keys, 3);
        let keys = batch.keys.values().next().unwrap();
        assert_eq!(keys.get(&0x0D), Some(&1));
        assert_eq!(keys.get(&VK_NUMPAD_ENTER), Some(&2));
        assert!(batch.shortcuts.is_empty());
    }

    const KEY_VK_FOR_TEST: u16 = 0x5A; // Z
}
