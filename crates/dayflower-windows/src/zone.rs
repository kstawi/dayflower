// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.
//
// Parts of this file follow dotnet/runtime v10.0.14 (https://github.com/dotnet/runtime), Copyright (c) .NET
// Foundation and Contributors, under the MIT License; see THIRD-PARTY-NOTICES.md: the `dotnet` module (from
// TimeZoneInfo.cs) and the functions whose comments name a .NET source file.

//! The PC's own time zone (decided by the project owner on 2026-12-10 and 2026-12-11).
//!
//! Showing a moment (`LocalZone::tz`) follows Windows' own conversion, the taskbar clock's: the builder asks
//! `SystemTimeToTzSpecificLocalTimeEx` for the offset at every moment where Windows' yearly data (the key's `TZI` and
//! its `Dynamic DST` years) can make it change, refines each change to the second, and hands the changes (1601 to the
//! year after the last `Dynamic DST` year) and a POSIX rule from the last entry to jiff as TZif data.
//!
//! A clock time to a moment (`LocalZone::at`) follows .NET's reading of local times, as the C# app's `TimeZones.At`
//! does (the `dotnet` module), and the zone's IANA name is the one .NET gives (`local_zone_id`).

use std::collections::BTreeSet;
use std::io;

use jiff::tz::{Offset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{U_ZERO_ERROR, ucal_getTimeZoneIDForWindowsID};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RegGetValueW};
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, GetDynamicTimeZoneInformation,
    GetDynamicTimeZoneInformationEffectiveYears, GetTimeZoneInformationForYear,
    SystemTimeToTzSpecificLocalTime, SystemTimeToTzSpecificLocalTimeEx, TIME_ZONE_ID_INVALID,
    TIME_ZONE_INFORMATION,
};
use windows::core::{PCSTR, PCWSTR};

/// The PC's own zone: `tz` shows moments as Windows does; [`at`](Self::at) reads a clock time as the C# app does.
pub struct LocalZone {
    pub tz: TimeZone,
    /// The ID .NET's `TimeZoneInfo.Local` has: Windows' key for the zone, or, for a zone Windows has no key for, its
    /// standard name, or "Local".
    pub id: String,
    clock: Clock,
}

enum Clock {
    Rules(dotnet::Zone),
    /// One offset in seconds: daylight saving switched off (.NET's single offset), or the zone .NET makes when
    /// Windows can't say.
    Fixed(i64),
}

/// Windows' answer for the PC's zone, read anew on every call (cheap), so a change of zone can be told.
pub fn current() -> io::Result<DYNAMIC_TIME_ZONE_INFORMATION> {
    // SAFETY: an all-zero DYNAMIC_TIME_ZONE_INFORMATION is valid; Windows writes it whole.
    let mut info: DYNAMIC_TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid, writable DYNAMIC_TIME_ZONE_INFORMATION.
    if unsafe { GetDynamicTimeZoneInformation(&mut info) } == TIME_ZONE_ID_INVALID {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

/// The PC's own zone, built from Windows' answer now.
///
/// # Errors
///
/// When Windows can't say the zone or answer for it; the caller then takes [`LocalZone::unknown`].
pub fn local_zone() -> io::Result<LocalZone> {
    zone_from(&current()?)
}

impl LocalZone {
    /// What .NET's `TimeZoneInfo.Local` is when Windows can't say the zone (TimeZoneInfo.Win32.cs,
    /// `GetLocalTimeZone`): ID "Local", UTC's offset and no daylight saving.
    pub fn unknown() -> Self {
        Self {
            tz: TimeZone::UTC,
            id: "Local".to_owned(),
            clock: Clock::Fixed(0),
        }
    }

    /// `TimeZones.At(clock, null)`: the moment a clock time on screen stands for, at the offset .NET gives it, as a
    /// fixed offset like C#'s `DateTimeOffset`. A time skipped by a clock change moves on an hour; a repeated time
    /// counts as standard time (.NET's reading of local times). `None` past jiff's last moment (late on
    /// 30 December 9999 UTC), where C# still has one.
    pub fn at(&self, clock: jiff::civil::DateTime) -> Option<ZonedDateTime> {
        self.read(clock).1
    }

    /// What .NET says of a clock time: skipped (IsInvalidTime), and `At`'s moment. (`At` doesn't ask whether a time
    /// is repeated, and nothing else in the app does, so .NET's IsAmbiguousTime isn't ported.)
    fn read(&self, wall: jiff::civil::DateTime) -> (bool, Option<ZonedDateTime>) {
        let secs = local_secs(&wall);
        let nanos = wall.subsec_nanosecond();
        let moment = |s: i64, offset_ticks: i64| {
            let ticks = dotnet::local_ticks(s, nanos) - offset_ticks;
            let offset =
                Offset::from_seconds(i32::try_from(offset_ticks / dotnet::TPS).ok()?).ok()?;
            Some(
                Timestamp::new(dotnet::unix_secs(ticks), nanos)
                    .ok()?
                    .to_zoned_datetime(TimeZone::fixed(offset)),
            )
        };
        match &self.clock {
            Clock::Fixed(offset) => (false, moment(secs, offset * dotnet::TPS)),
            Clock::Rules(zone) => {
                let invalid = zone.is_invalid(dotnet::local_ticks(secs, nanos));
                let secs = if invalid { secs + 3600 } else { secs };
                (
                    invalid,
                    moment(secs, zone.local_offset(dotnet::local_ticks(secs, nanos))),
                )
            }
        }
    }
}

/// A clock time's whole seconds since 1970 on its own clock.
fn local_secs(wall: &jiff::civil::DateTime) -> i64 {
    days_from_civil(wall.year() as i64, wall.month() as u32, wall.day() as u32) * 86400
        + wall.hour() as i64 * 3600
        + wall.minute() as i64 * 60
        + wall.second() as i64
}

/// The zone Windows' answer stands for.
///
/// # Errors
///
/// When Windows' data for the zone can't be read or its conversion fails. .NET then falls back to the rule in the
/// answer itself: [`zone_from_answer`].
pub fn zone_from(info: &DYNAMIC_TIME_ZONE_INFORMATION) -> io::Result<LocalZone> {
    build(info, true)
}

/// The zone from the rule in Windows' answer alone, without the key's data: .NET's `GetLocalTimeZoneFromWin32Data`
/// (TimeZoneInfo.Win32.cs), which it takes when the key gives no zone, before its last resort
/// ([`LocalZone::unknown`]).
///
/// # Errors
///
/// When Windows' one-rule conversion fails or the offset is out of range.
pub fn zone_from_answer(info: &DYNAMIC_TIME_ZONE_INFORMATION) -> io::Result<LocalZone> {
    build(info, false)
}

fn build(info: &DYNAMIC_TIME_ZONE_INFORMATION, use_key: bool) -> io::Result<LocalZone> {
    let key = key_name(info);
    // The key's own rule, as .NET reads it (one registry value; enumerating every zone costs ~40 ms).
    let registered = if key.is_empty() || !use_key {
        None
    } else {
        registry_tzi(&key)?
    };
    // shortcut: without the key's data, .NET first looks for a registered zone with the answer's rule; only
    // reachable with a custom zone set by a program, or a broken key. Add that search if one turns up.
    let Some(default) = registered else {
        return from_answer(info);
    };
    // The yearly rules as Windows has them, whatever the switch says.
    let rules = Rules {
        default,
        ..rules(&DYNAMIC_TIME_ZONE_INFORMATION {
            DynamicDaylightTimeDisabled: false,
            ..*info
        })?
    };
    if info.DynamicDaylightTimeDisabled {
        // .NET's TryGetTimeZone(key, dstDisabled: true) drops every rule, history included, and keeps the key's own
        // standard offset. What the taskbar shows then is not checked; until it is, both directions use .NET's offset.
        return fixed(key, seconds(default.base_offset())?);
    }
    let tz = from_windows(&key, &rules, |t| windows_offset(info, t))?;
    Ok(LocalZone {
        tz,
        id: key,
        clock: Clock::Rules(dotnet::Zone::new(&rules)),
    })
}

/// .NET's `GetLocalTimeZoneFromWin32Data` (TimeZoneInfo.Win32.cs): the rule in Windows' answer alone, with its
/// daylight saving whatever the switch says (.NET passes `dstDisabled` false on this path), and without daylight
/// saving only when Windows or jiff refuses that rule (.NET: when its own checks of it throw; the two sets of refused
/// rules may differ, not checked). The ID is the zone's standard name, or "Local".
fn from_answer(info: &DYNAMIC_TIME_ZONE_INFORMATION) -> io::Result<LocalZone> {
    let rules = Rules {
        default: Tzi::from(info),
        first_year: 0,
        years: vec![],
    };
    let id = Some(utf16_until_null(&info.StandardName))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Local".to_owned());
    // Not checked against .NET or the taskbar: a zone without a key can't be made on this PC without changing its
    // settings.
    match from_windows("Local", &rules, |t| {
        static_offset(&tzi_struct(&rules.default), t)
    }) {
        Ok(tz) => Ok(LocalZone {
            tz,
            id,
            clock: Clock::Rules(dotnet::Zone::new(&rules)),
        }),
        Err(_) => fixed(id, seconds(rules.default.base_offset())?),
    }
}

/// An offset in minutes as seconds; Windows' data holds none past `i32`'s range, but a broken key could.
fn seconds(minutes: i64) -> io::Result<i32> {
    minutes
        .checked_mul(60)
        .and_then(|s| i32::try_from(s).ok())
        .ok_or_else(|| io::Error::other(format!("an offset of {minutes} minutes")))
}

/// A zone of one offset, in seconds.
fn fixed(id: String, offset: i32) -> io::Result<LocalZone> {
    let tz = Offset::from_seconds(offset)
        .map(TimeZone::fixed)
        .map_err(io::Error::other)?;
    Ok(LocalZone {
        tz,
        id,
        clock: Clock::Fixed(offset.into()),
    })
}

/// The key's own `TZI` value (`REG_TZI_FORMAT`), or `None` if Windows has no such zone.
fn registry_tzi(key: &str) -> io::Result<Option<Tzi>> {
    let path: Vec<u16> = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{key}")
        .encode_utf16()
        .chain([0])
        .collect();
    let name: Vec<u16> = "TZI".encode_utf16().chain([0]).collect();
    let mut buf = [0u8; 44];
    let mut len = buf.len() as u32;
    // SAFETY: NUL-terminated names; `buf` holds `len` writable bytes.
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    match rc.0 {
        0 => Ok(Tzi::from_reg_bytes(&buf[..len as usize])),
        2 => Ok(None), // ERROR_FILE_NOT_FOUND
        e => Err(io::Error::from_raw_os_error(e as i32)),
    }
}

/// Windows' own conversion for a registered zone (it reads the zone's data by its key).
fn windows_offset(info: &DYNAMIC_TIME_ZONE_INFORMATION, t: i64) -> io::Result<i32> {
    let mut local = SYSTEMTIME::default();
    // SAFETY: valid pointers to initialized structures and a writable SYSTEMTIME.
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(info), &to_systemtime(t), &mut local) }
        .map_err(io::Error::other)?;
    i32::try_from(from_systemtime(&local) - t).map_err(io::Error::other)
}

/// Windows' conversion with one rule given in full (the zone's own fields), as for a zone without a key.
fn static_offset(tzi: &TIME_ZONE_INFORMATION, t: i64) -> io::Result<i32> {
    let mut local = SYSTEMTIME::default();
    // SAFETY: valid pointers to initialized structures and a writable SYSTEMTIME.
    unsafe { SystemTimeToTzSpecificLocalTime(Some(tzi), &to_systemtime(t), &mut local) }
        .map_err(io::Error::other)?;
    i32::try_from(from_systemtime(&local) - t).map_err(io::Error::other)
}

fn tzi_struct(t: &Tzi) -> TIME_ZONE_INFORMATION {
    TIME_ZONE_INFORMATION {
        Bias: t.bias,
        StandardBias: t.standard_bias,
        DaylightBias: t.daylight_bias,
        StandardDate: t.standard_date,
        DaylightDate: t.daylight_date,
        // SAFETY: TIME_ZONE_INFORMATION is plain data (numbers and arrays of them); all zeros is a valid value.
        ..unsafe { std::mem::zeroed() }
    }
}

fn to_systemtime(t: i64) -> SYSTEMTIME {
    let (y, m, d) = civil_from_days(t.div_euclid(86400));
    let s = t.rem_euclid(86400);
    SYSTEMTIME {
        wYear: y as u16,
        wMonth: m as u16,
        wDayOfWeek: 0,
        wDay: d as u16,
        wHour: (s / 3600) as u16,
        wMinute: (s / 60 % 60) as u16,
        wSecond: (s % 60) as u16,
        wMilliseconds: 0,
    }
}

fn from_systemtime(st: &SYSTEMTIME) -> i64 {
    days_from_civil(st.wYear as i64, st.wMonth as u32, st.wDay as u32) * 86400
        + st.wHour as i64 * 3600
        + st.wMinute as i64 * 60
        + st.wSecond as i64
}

/// The zone Windows' conversion `probe` gives, from 1601 to the year after the last `Dynamic DST` year.
/// Every moment where the yearly data can make the offset change is asked: each year's DST start and
/// end and each 1 January, each on every clock any entry uses (its standard and daylight offsets, and
/// UTC). Between two such moments where the answers differ, the change is found to the second.
fn from_windows(
    name: &str,
    rules: &Rules,
    mut probe: impl FnMut(i64) -> io::Result<i32>,
) -> io::Result<TimeZone> {
    let end_year = (rules.last_year() + 1).max(FIRST_YEAR + 1);
    let entries: Vec<&Tzi> = std::iter::once(&rules.default)
        .chain(&rules.years)
        .collect();
    let clocks: BTreeSet<i64> = entries
        .iter()
        .flat_map(|t| [t.standard_offset(), t.daylight_offset(), t.base_offset()])
        .map(|m| m * 60)
        .chain([0])
        .collect();
    // SYSTEMTIME starts in 1601, so the first answer is taken a day in.
    let lo = days_from_civil(FIRST_YEAR as i64, 1, 2) * 86400;
    let hi = days_from_civil(end_year as i64, 12, 31) * 86400;
    let mut points = BTreeSet::from([lo]);
    for year in FIRST_YEAR..=end_year {
        let r = rules.for_year(year);
        let mut local = vec![days_from_civil(year as i64, 1, 1) * 86400];
        if r.has_dst() {
            local.extend([
                moment(&r.daylight_date, year),
                moment(&r.standard_date, year),
            ]);
        }
        points.extend(
            local
                .iter()
                .flat_map(|l| clocks.iter().map(move |k| l - k))
                .filter(|t| (lo..hi).contains(t)),
        );
    }
    let points: Vec<i64> = points.into_iter().collect();
    let mut changes = vec![(lo, probe(lo)?)];
    let (mut prev_t, mut prev) = changes[0];
    for &t in &points[1..] {
        let cur = probe(t)?;
        while cur != prev {
            let (mut a, mut b) = (prev_t, t);
            while b - a > 1 {
                let mid = a + (b - a) / 2;
                if probe(mid)? == prev {
                    a = mid;
                } else {
                    b = mid;
                }
            }
            prev = probe(b)?;
            prev_t = b;
            changes.push((b, prev));
        }
        prev_t = t;
    }
    // TZif wants a DST flag: daylight when the offset is that year's daylight offset and not its standard one.
    let state = |(t, offset): (i64, i32)| {
        let r = rules.for_year(civil_from_days((t + offset as i64).div_euclid(86400)).0 as i32);
        let dst = r.has_dst()
            && i64::from(offset) == r.daylight_offset() * 60
            && i64::from(offset) != r.standard_offset() * 60;
        State { offset, dst }
    };
    let initial = state(changes[0]);
    let mut transitions: Vec<(i64, State)> =
        changes[1..].iter().map(|&c| (c.0, state(c))).collect();
    let last_entry = rules.for_year(end_year);
    if !last_entry.has_dst()
        && let Some(last) = transitions.last_mut()
    {
        // jiff wants the last change to agree with the footer, which calls every offset standard
        // (Alberta keeps 2026's daylight offset as its standard one from 2027).
        last.1.dst = false;
    }
    TimeZone::tzif(name, &tzif(initial, &transitions, &posix(last_entry))?)
        .map_err(io::Error::other)
}

/// Local seconds since 1970 of a rule date in `year` (relative: week 5 = last; absolute: month/day).
fn moment(st: &SYSTEMTIME, year: i32) -> i64 {
    let (year, month) = (year as i64, st.wMonth as u32);
    let day = if st.wYear == 0 {
        let first = days_from_civil(year, month, 1);
        let mut d = first
            + (st.wDayOfWeek as i64 - weekday(first)).rem_euclid(7)
            + 7 * (st.wDay as i64 - 1);
        while d >= first + days_in_month(year, month) {
            d -= 7;
        }
        d
    } else {
        days_from_civil(year, month, st.wDay as u32)
    };
    day * 86400 + time_of_day(st)
}
/// One year's rule as Windows stores it (`REG_TZI_FORMAT`). Biases in minutes: UTC = local + bias.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tzi {
    bias: i32,
    standard_bias: i32,
    daylight_bias: i32,
    standard_date: SYSTEMTIME,
    daylight_date: SYSTEMTIME,
}

/// A zone's rules: the key's own `TZI`, and its `Dynamic DST` years (`first_year` on), if any.
#[derive(Clone, Debug, PartialEq)]
struct Rules {
    default: Tzi,
    first_year: i32,
    years: Vec<Tzi>,
}

impl From<&TIME_ZONE_INFORMATION> for Tzi {
    fn from(t: &TIME_ZONE_INFORMATION) -> Tzi {
        Tzi {
            bias: t.Bias,
            standard_bias: t.StandardBias,
            daylight_bias: t.DaylightBias,
            standard_date: t.StandardDate,
            daylight_date: t.DaylightDate,
        }
    }
}

impl From<&DYNAMIC_TIME_ZONE_INFORMATION> for Tzi {
    fn from(t: &DYNAMIC_TIME_ZONE_INFORMATION) -> Tzi {
        Tzi {
            bias: t.Bias,
            standard_bias: t.StandardBias,
            daylight_bias: t.DaylightBias,
            standard_date: t.StandardDate,
            daylight_date: t.DaylightDate,
        }
    }
}

impl Tzi {
    fn from_reg_bytes(b: &[u8]) -> Option<Tzi> {
        if b.len() != 44 {
            return None;
        }
        let i = |o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let st = |o: usize| {
            let w = |k: usize| u16::from_le_bytes(b[o + 2 * k..o + 2 * k + 2].try_into().unwrap());
            SYSTEMTIME {
                wYear: w(0),
                wMonth: w(1),
                wDayOfWeek: w(2),
                wDay: w(3),
                wHour: w(4),
                wMinute: w(5),
                wSecond: w(6),
                wMilliseconds: w(7),
            }
        };
        Some(Tzi {
            bias: i(0),
            standard_bias: i(4),
            daylight_bias: i(8),
            standard_date: st(12),
            daylight_date: st(28),
        })
    }

    /// The offsets east of UTC in minutes, in `i64` so a broken key's sum can't overflow.
    fn base_offset(&self) -> i64 {
        -i64::from(self.bias)
    }

    fn standard_offset(&self) -> i64 {
        -(i64::from(self.bias) + i64::from(self.standard_bias))
    }

    fn daylight_offset(&self) -> i64 {
        -(i64::from(self.bias) + i64::from(self.daylight_bias))
    }

    fn has_dst(&self) -> bool {
        self.standard_date.wMonth != 0 && self.daylight_date.wMonth != 0
    }
}

impl Rules {
    fn last_year(&self) -> i32 {
        self.first_year + self.years.len() as i32 - 1
    }

    /// The entry for `year`: the first entry before the range, the last after it (as Windows and .NET do).
    fn for_year(&self, year: i32) -> &Tzi {
        if self.years.is_empty() {
            return &self.default;
        }
        &self.years[(year - self.first_year).clamp(0, self.years.len() as i32 - 1) as usize]
    }
}

fn key_name(d: &DYNAMIC_TIME_ZONE_INFORMATION) -> String {
    let n = d
        .TimeZoneKeyName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(d.TimeZoneKeyName.len());
    String::from_utf16_lossy(&d.TimeZoneKeyName[..n])
}

fn utf16_until_null(text: &[u16]) -> String {
    let n = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..n])
}

/// The key's rules through Windows' functions (the same values as the registry, checked for every
/// zone and year on the measuring PC).
fn rules(info: &DYNAMIC_TIME_ZONE_INFORMATION) -> io::Result<Rules> {
    const ERROR_FILE_NOT_FOUND: u32 = 2; // no Dynamic DST key
    let default = Tzi::from(info);
    let (mut first, mut last) = (0, 0);
    // SAFETY: valid pointers to an initialized structure and two writable u32s.
    match unsafe { GetDynamicTimeZoneInformationEffectiveYears(info, &mut first, &mut last) } {
        0 => {}
        ERROR_FILE_NOT_FOUND => {
            return Ok(Rules {
                default,
                first_year: 0,
                years: vec![],
            });
        }
        e => return Err(io::Error::from_raw_os_error(e as i32)),
    }
    let years = (first..=last)
        .map(|y| {
            // SAFETY: TIME_ZONE_INFORMATION is plain data; all zeros is a valid value, and Windows writes it whole.
            let mut t: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: valid pointers; `t` is writable.
            unsafe { GetTimeZoneInformationForYear(y as u16, Some(info), &mut t) }
                .map(|_| Tzi::from(&t))
                .map_err(io::Error::other)
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok(Rules {
        default,
        first_year: first as i32,
        years,
    })
}

/// Explicit transitions start here (Windows' first year); before it, the 1601 state holds.
const FIRST_YEAR: i32 = 1601;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    offset: i32,
    dst: bool,
}

/// Seconds after local midnight of a rule time. Milliseconds round up to the next second (TZif holds
/// whole seconds). Every millisecond value on the measuring PC is `23:59:59.999`, so the zone changes
/// 1 ms after .NET there.
fn time_of_day(st: &SYSTEMTIME) -> i64 {
    st.wHour as i64 * 3600
        + st.wMinute as i64 * 60
        + st.wSecond as i64
        + i64::from(st.wMilliseconds > 0)
}

/// POSIX TZ string for one entry, used after the last explicit year. No zone's last entry on the
/// measuring PC has a January year marker, which this form couldn't express the .NET way.
fn posix(r: &Tzi) -> String {
    let std = r.standard_offset() * 60;
    if !r.has_dst() {
        return format!("<{}>{}", abbr(std), posix_offset(std));
    }
    let dst = r.daylight_offset() * 60;
    let rule = |st: &SYSTEMTIME| {
        let date = if st.wYear == 0 {
            format!("M{}.{}.{}", st.wMonth, st.wDay, st.wDayOfWeek)
        } else {
            // Jn counts 1..=365 and never 29 February: a fixed month and day in every year, as .NET reads it, except
            // that .NET cuts a day past the month's end to its last day, where Jn runs on into the next month.
            format!(
                "J{}",
                days_from_civil(2001, st.wMonth as u32, st.wDay as u32)
                    - days_from_civil(2001, 1, 1)
                    + 1
            )
        };
        let t = time_of_day(st);
        format!("{date}/{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    };
    format!(
        "<{}>{}<{}>{},{},{}",
        abbr(std),
        posix_offset(std),
        abbr(dst),
        posix_offset(dst),
        rule(&r.daylight_date),
        rule(&r.standard_date)
    )
}

fn abbr(offset: i64) -> String {
    let (sign, o) = if offset < 0 {
        ('-', -offset)
    } else {
        ('+', offset)
    };
    match (o / 60 % 60, o % 60) {
        (0, 0) => format!("{sign}{:02}", o / 3600),
        (m, 0) => format!("{sign}{:02}{m:02}", o / 3600),
        (m, s) => format!("{sign}{:02}{m:02}{s:02}", o / 3600),
    }
}

/// POSIX writes the offset west of UTC: +01:00 is "-1".
fn posix_offset(offset: i64) -> String {
    let (sign, o) = if offset > 0 {
        ("-", offset)
    } else {
        ("", -offset)
    };
    format!("{sign}{}:{:02}:{:02}", o / 3600, o / 60 % 60, o % 60)
}

/// TZif version 2 bytes (RFC 8536). jiff checks that the footer agrees with the last transition.
fn tzif(initial: State, transitions: &[(i64, State)], footer: &str) -> io::Result<Vec<u8>> {
    let too_many = || io::Error::other("more than 255 local time types or abbreviation bytes");
    let mut types = vec![initial];
    let indices = transitions
        .iter()
        .map(|(_, s)| {
            let i = types.iter().position(|t| t == s).unwrap_or_else(|| {
                types.push(*s);
                types.len() - 1
            });
            u8::try_from(i).map_err(|_| too_many())
        })
        .collect::<io::Result<Vec<u8>>>()?;
    let mut chars = String::new();
    let mut desig = vec![];
    for t in &types {
        // Every abbreviation starts with its sign, so a match can only start at an abbreviation.
        let a = format!("{}\0", abbr(t.offset.into()));
        let i = chars.find(&a).unwrap_or_else(|| {
            chars.push_str(&a);
            chars.len() - a.len()
        });
        desig.push(u8::try_from(i).map_err(|_| too_many())?);
    }
    let header = |out: &mut Vec<u8>, timecnt: usize, typecnt: usize, charcnt: usize| {
        out.extend(b"TZif2");
        out.extend([0; 15]);
        for n in [0, 0, 0, timecnt, typecnt, charcnt] {
            out.extend((n as u32).to_be_bytes());
        }
    };
    let mut out = vec![];
    // Version 1 block: one UTC type, read only by v1 readers.
    header(&mut out, 0, 1, 1);
    out.extend([0; 7]);
    header(&mut out, transitions.len(), types.len(), chars.len());
    for (t, _) in transitions {
        out.extend(t.to_be_bytes());
    }
    out.extend(indices);
    for (t, d) in types.iter().zip(&desig) {
        out.extend(t.offset.to_be_bytes());
        out.extend([t.dst as u8, *d]);
    }
    out.extend(chars.as_bytes());
    out.push(b'\n');
    out.extend(footer.as_bytes());
    out.push(b'\n');
    Ok(out)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// 0 = Sunday, as in SYSTEMTIME.
fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

fn days_in_month(y: i64, m: u32) -> i64 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)
}

/// The IANA name .NET gives a Windows time zone ID (`TimeZoneInfo.TryConvertWindowsIdToIanaId(id, out iana)`, in
/// TimeZoneInfo.FullGlobalizationData.cs, with pal_timeZoneInfo.c): "UTC" in any letter case is "Etc/UTC"; an ID
/// with a backslash, line feed or carriage return has none; otherwise Windows' ICU answers
/// (`ucal_getTimeZoneIDForWindowsID` with ICU's default region), read into .NET's 100 characters.
pub fn iana_id(windows_id: &str) -> Option<String> {
    if windows_id.eq_ignore_ascii_case("utc") {
        return Some("Etc/UTC".to_owned());
    }
    if windows_id.contains(['\\', '\n', '\r']) {
        return None;
    }
    let id: Vec<u16> = windows_id.encode_utf16().chain([0]).collect();
    let mut buffer = [0u16; 100];
    let mut status = U_ZERO_ERROR;
    // SAFETY: the ID is null-terminated (length -1), no region is passed, and the buffer is as long as given.
    let length = unsafe {
        ucal_getTimeZoneIDForWindowsID(
            id.as_ptr(),
            -1,
            PCSTR::null(),
            buffer.as_mut_ptr(),
            100,
            &mut status,
        )
    };
    // A warning (a full buffer without a closing null) still counts, as in .NET.
    let length = usize::try_from(length)
        .ok()
        .filter(|&n| n > 0 && status.0 <= 0)?;
    Some(String::from_utf16_lossy(
        &buffer[..length.min(buffer.len())],
    ))
}

/// C#'s `TimeZones.LocalId` for the zone .NET's `TimeZoneInfo.Local` names `id`: .NET counts an ID of "UTC" in any
/// letter case as an IANA name already (`HasIanaId`), so it stays as it is; another goes through [`iana_id`], and
/// "UTC" stands in when it has none (TimeZones.cs:13-16).
pub fn local_zone_id(id: &str) -> String {
    if id.eq_ignore_ascii_case("UTC") {
        return id.to_owned();
    }
    iana_id(id).unwrap_or_else(|| "UTC".to_owned())
}

/// .NET's reading of the Windows rules and of a clock time, following .NET 10's TimeZoneInfo.cs and
/// TimeZoneInfo.Win32.cs (`TryCreateAdjustmentRules`, `CreateAdjustmentRuleFromTimeZoneInformation`,
/// `GetUtcOffset` of a clock time through `GetIsDaylightSavings`, `GetIsInvalidTime`, `CheckIsDst`,
/// `TransitionTimeToDateTime`). Times are .NET ticks (100 ns since 0001-01-01).
mod dotnet {
    use super::{Rules, Tzi, civil_from_days, days_from_civil, days_in_month, weekday};
    use windows::Win32::Foundation::SYSTEMTIME;

    pub(super) const TPS: i64 = 10_000_000;
    pub(super) const DAY: i64 = 86_400 * TPS;
    pub(super) const UNIX_DAYS: i64 = 719_162; // days from 0001-01-01 to 1970-01-01

    /// A TransitionTime: floating (week 1..=5, 5 = last) or fixed (day of month). .NET reports
    /// `Day == 1` for every floating rule, which is what makes January rules count as year markers.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) struct Tt {
        fixed: bool,
        month: u32,
        week: u32,
        day: u32,
        dow: i64,
        tod: i64,
    }

    impl Tt {
        fn from(st: &SYSTEMTIME) -> Tt {
            let tod = (((st.wHour as i64 * 60 + st.wMinute as i64) * 60 + st.wSecond as i64)
                * 1000
                + st.wMilliseconds as i64)
                * 10_000;
            let fixed = st.wYear != 0;
            Tt {
                fixed,
                month: st.wMonth as u32,
                week: if fixed { 0 } else { st.wDay as u32 },
                day: if fixed { st.wDay as u32 } else { 1 },
                dow: if fixed { 0 } else { st.wDayOfWeek as i64 },
                tod,
            }
        }

        /// "< 12:00:01 AM" on 1 January.
        pub(super) fn year_marker(&self) -> bool {
            self.month == 1 && self.day == 1 && self.tod < TPS
        }

        /// TransitionTimeToDateTime.
        fn in_year(&self, year: i32) -> i64 {
            let y = year as i64;
            let day = if self.fixed {
                let dim = days_in_month(y, self.month) as u32;
                days_from_civil(
                    y,
                    self.month,
                    if self.day > 28 {
                        self.day.min(dim)
                    } else {
                        self.day
                    },
                )
            } else {
                let first = days_from_civil(y, self.month, 1);
                let mut d =
                    first + (self.dow - weekday(first)).rem_euclid(7) + 7 * (self.week as i64 - 1);
                while d >= first + days_in_month(y, self.month) {
                    d -= 7;
                }
                d
            };
            (day + UNIX_DAYS) * DAY + self.tod
        }
    }

    /// An AdjustmentRule, covering whole local years `from..=to`.
    pub(super) struct Rule {
        from: i32,
        to: i32,
        pub(super) dst_delta: i64,
        pub(super) base_delta: i64,
        pub(super) start: Tt,
        pub(super) end: Tt,
    }

    impl Rule {
        pub(super) fn has_daylight_saving(&self) -> bool {
            self.dst_delta != 0 || self.start.tod != 0 || self.end.tod != 10_000
        }
    }

    pub(super) struct Zone {
        pub(super) base: i64,
        rules: Vec<Rule>,
    }

    impl Zone {
        /// TryCreateAdjustmentRules: the first rule reaches back to the year 1, the last on to 9999.
        pub(super) fn new(r: &Rules) -> Zone {
            let default_bias = r.default.bias;
            let rule = |t: &Tzi, from: i32, to: i32| -> Option<Rule> {
                let base_delta = (i64::from(default_bias) - i64::from(t.bias)) * 60 * TPS;
                if t.standard_date.wMonth == 0 {
                    // No DST that year: a rule only if its bias differs, with 1 Jan 00:00 / 00:00:00.001 as
                    // its transitions (so both count as year markers). StandardBias is never read.
                    let jan1 = |tod| Tt {
                        fixed: true,
                        month: 1,
                        week: 0,
                        day: 1,
                        dow: 0,
                        tod,
                    };
                    return (t.bias != default_bias).then_some(Rule {
                        from,
                        to,
                        dst_delta: 0,
                        base_delta,
                        start: jan1(0),
                        end: jan1(10_000),
                    });
                }
                let (start, end) = (Tt::from(&t.daylight_date), Tt::from(&t.standard_date));
                // A year whose start equals its end gets no rule, and loses its bias with it.
                (start != end).then_some(Rule {
                    from,
                    to,
                    dst_delta: -(t.daylight_bias as i64) * 60 * TPS,
                    base_delta,
                    start,
                    end,
                })
            };
            let n = r.years.len();
            let rules = match n {
                0 => vec![rule(&r.default, i32::MIN, i32::MAX)],
                1 => vec![rule(&r.years[0], i32::MIN, i32::MAX)],
                _ => r
                    .years
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        let y = r.first_year + i as i32;
                        rule(
                            t,
                            if i == 0 { i32::MIN } else { y },
                            if i == n - 1 { i32::MAX } else { y },
                        )
                    })
                    .collect(),
            };
            Zone {
                base: -(default_bias as i64) * 60 * TPS,
                rules: rules.into_iter().flatten().collect(),
            }
        }

        pub(super) fn rule(&self, year: i32) -> Option<&Rule> {
            self.rules.iter().find(|r| r.from <= year && year <= r.to)
        }
    }

    /// .NET's reading of a clock time (a DateTime of kind Unspecified), as `TimeZones.At` uses it. Each
    /// takes the rule of the clock time's own year and that year's DST start and end on the clock.
    impl Zone {
        fn local_rule(&self, local: i64) -> Option<(&Rule, i64, i64)> {
            let year = year_of(local);
            let rule = self.rule(year).filter(|r| r.has_daylight_saving())?;
            Some((rule, rule.start.in_year(year), rule.end.in_year(year)))
        }

        /// GetUtcOffset(DateTime, TimeZoneInfo) via GetIsDaylightSavings: a skipped or repeated time
        /// counts as standard time.
        pub(super) fn local_offset(&self, local: i64) -> i64 {
            let Some(rule) = self.rule(year_of(local)) else {
                return self.base;
            };
            let std = self.base + rule.base_delta;
            let Some((_, ds, de)) = self.local_rule(local) else {
                return std;
            };
            let shift = if rule.dst_delta > 0 {
                rule.dst_delta
            } else {
                0
            };
            let start = if rule.start.year_marker() {
                ticks(year_of(ds), 1, 1)
            } else {
                ds + shift
            };
            let end = if rule.end.year_marker() {
                ticks(year_of(de) + 1, 1, 1) - 1
            } else {
                de - shift
            };
            std + if check_is_dst(start, local, end) {
                rule.dst_delta
            } else {
                0
            }
        }

        /// IsInvalidTime / GetIsInvalidTime.
        pub(super) fn is_invalid(&self, local: i64) -> bool {
            let Some((rule, ds, de)) = self.local_rule(local) else {
                return false;
            };
            let d = rule.dst_delta;
            let (s, e) = match d {
                0 => return false,
                d if d < 0 && rule.end.year_marker() => return false,
                d if d < 0 => (de, de - d),
                _ if rule.start.year_marker() => return false,
                _ => (ds, ds + d),
            };
            in_window(local, s, e)
        }
    }

    /// GetIsInvalidTime's window `[s, e)`, and when it spans two years also the same window a year later and a year
    /// earlier.
    fn in_window(t: i64, s: i64, e: i64) -> bool {
        let inside = |s: i64, e: i64| t >= s && t < e;
        inside(s, e)
            || (year_of(s) != year_of(e)
                && [1, -1]
                    .iter()
                    .any(|&k| inside(add_years(s, k), add_years(e, k))))
    }

    /// Ticks of a clock time given as local seconds since 1970 plus nanoseconds.
    pub(super) fn local_ticks(local_secs: i64, nanos: i32) -> i64 {
        local_secs * TPS + UNIX_DAYS * DAY + nanos as i64 / 100
    }

    /// Whole seconds since 1970 of a tick count (rounded down).
    pub(super) fn unix_secs(t: i64) -> i64 {
        (t - UNIX_DAYS * DAY).div_euclid(TPS)
    }

    /// CheckIsDst, as a clock time reaches it (`ignoreYearAdjustment` false): moves the end and the time into the
    /// start's year first.
    fn check_is_dst(start: i64, t: i64, end: i64) -> bool {
        let (mut t, mut end) = (t, end);
        let sy = year_of(start);
        if sy != year_of(end) {
            end = add_years(end, sy - year_of(end));
        }
        if sy != year_of(t) {
            t = add_years(t, sy - year_of(t));
        }
        if start > end {
            t < end || t >= start
        } else {
            t >= start && t < end
        }
    }

    fn ticks(y: i32, m: u32, d: u32) -> i64 {
        (days_from_civil(y as i64, m, d) + UNIX_DAYS) * DAY
    }

    pub(super) fn year_of(t: i64) -> i32 {
        civil_from_days(t.div_euclid(DAY) - UNIX_DAYS).0 as i32
    }

    /// DateTime.AddYears: 29 February becomes 28 February in a common year.
    fn add_years(t: i64, n: i32) -> i64 {
        let (y, m, d) = civil_from_days(t.div_euclid(DAY) - UNIX_DAYS);
        let y = y + n as i64;
        let d = d.min(days_in_month(y, m) as u32);
        (days_from_civil(y, m, d) + UNIX_DAYS) * DAY + t.rem_euclid(DAY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Time::EnumDynamicTimeZoneInformation;

    fn st(month: u16, dow: u16, week: u16, hour: u16) -> SYSTEMTIME {
        SYSTEMTIME {
            wYear: 0,
            wMonth: month,
            wDayOfWeek: dow,
            wDay: week,
            wHour: hour,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        }
    }

    fn tzi(bias: i32, daylight_bias: i32, end: SYSTEMTIME, start: SYSTEMTIME) -> Tzi {
        Tzi {
            bias,
            standard_bias: 0,
            daylight_bias,
            standard_date: end,
            daylight_date: start,
        }
    }

    fn cet() -> Tzi {
        tzi(-60, -60, st(10, 0, 5, 3), st(3, 0, 5, 2))
    }

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn off(tz: &TimeZone, s: &str) -> i32 {
        tz.to_offset(ts(s)).seconds()
    }

    fn wall(s: &str) -> jiff::civil::DateTime {
        s.parse().unwrap()
    }

    /// A zone with one made-up rule, built by asking Windows' one-rule conversion.
    fn windows_built(r: Tzi) -> TimeZone {
        from_windows(
            "Test",
            &Rules {
                default: r,
                first_year: 0,
                years: vec![],
            },
            |t| static_offset(&tzi_struct(&r), t),
        )
        .unwrap()
    }

    /// Windows' answer for a made-up zone without a key, as a custom zone set by hand would give it.
    fn without_key(r: Tzi, switch_off: bool) -> DYNAMIC_TIME_ZONE_INFORMATION {
        // SAFETY: an all-zero DYNAMIC_TIME_ZONE_INFORMATION is valid.
        let mut info: DYNAMIC_TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        (info.Bias, info.StandardBias, info.DaylightBias) =
            (r.bias, r.standard_bias, r.daylight_bias);
        (info.StandardDate, info.DaylightDate) = (r.standard_date, r.daylight_date);
        info.DynamicDaylightTimeDisabled = switch_off;
        info
    }

    /// Every zone the running Windows has.
    fn all() -> Vec<DYNAMIC_TIME_ZONE_INFORMATION> {
        (0..)
            .map_while(|i| {
                // SAFETY: an all-zero DYNAMIC_TIME_ZONE_INFORMATION is valid and writable.
                let mut d: DYNAMIC_TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
                (unsafe { EnumDynamicTimeZoneInformation(i, &mut d) } == 0).then_some(d)
            })
            .collect()
    }

    fn find(key: &str) -> DYNAMIC_TIME_ZONE_INFORMATION {
        all()
            .into_iter()
            .find(|d| key_name(d).eq_ignore_ascii_case(key))
            .unwrap()
    }

    /// The TZif data names each kind of offset by a byte, and the start of its abbreviation by a byte: past 255 it's an
    /// error, not a panic or a wrong index, so the fallbacks run. (Each abbreviation here takes 6 bytes, "+0001".)
    #[test]
    fn too_many_offsets_are_an_error() {
        let state = |minutes: i32| State {
            offset: minutes * 60,
            dst: false,
        };
        let changes = |n: i32| {
            (1..=n)
                .map(|i| (i64::from(i) * 86400, state(i)))
                .collect::<Vec<_>>()
        };
        assert!(tzif(state(0), &changes(40), "<+00>0").is_ok());
        assert!(tzif(state(0), &changes(50), "<+00>0").is_err());
    }

    /// A bias no real zone has (a broken key, or a made-up answer) is an error, not an overflow, so the fallbacks run.
    #[test]
    fn an_absurd_bias_is_an_error() {
        for bias in [i32::MAX, i32::MIN, 40_000_000] {
            assert!(
                zone_from(&without_key(
                    tzi(bias, -60, st(10, 0, 5, 3), st(3, 0, 5, 2)),
                    false
                ))
                .is_err(),
                "{bias}"
            );
        }
        assert!(seconds(i64::from(i32::MAX)).is_err());
        assert_eq!(seconds(-60).unwrap(), -3600);
    }

    #[test]
    fn civil_round_trip() {
        for d in [-200_000, -1, 0, 1, 59, 20_000, 33_000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(weekday(days_from_civil(2026, 12, 11)), 5); // a Friday
    }

    #[test]
    fn windows_built_one_rule_explicit_then_footer() {
        let tz = windows_built(cet());
        assert_eq!(off(&tz, "2026-03-29T00:59:59Z"), 3600);
        assert_eq!(off(&tz, "2026-03-29T01:00:00Z"), 7200);
        assert_eq!(off(&tz, "2026-10-25T00:59:59Z"), 7200);
        assert_eq!(off(&tz, "2026-10-25T01:00:00Z"), 3600);
        assert_eq!(off(&tz, "2050-07-01T00:00:00Z"), 7200); // footer
        assert_eq!(off(&tz, "1601-07-01T00:00:00Z"), 7200); // explicit from 1601
        assert_eq!(off(&tz, "1500-07-01T00:00:00Z"), 3600); // before 1601: the state on 2 January 1601
    }

    #[test]
    fn windows_built_matches_windows_hour_by_hour() {
        // Southern rule with a 23:59:59.999 start and a negative-offset zone, checked against Windows'
        // own one-rule conversion every hour of 2025-2027 and of 2049-2051 (the footer).
        let mut start = st(10, 6, 1, 23);
        (start.wMinute, start.wSecond, start.wMilliseconds) = (59, 59, 999);
        for r in [
            cet(),
            tzi(-570, -30, st(4, 0, 1, 3), st(10, 0, 1, 2)),
            tzi(180, -60, st(2, 6, 3, 23), start),
        ] {
            let tz = windows_built(r);
            for y in [2025, 2049] {
                let from = days_from_civil(y, 1, 1) * 86400;
                for t in (from..from + 3 * 366 * 86400).step_by(3600) {
                    let windows = static_offset(&tzi_struct(&r), t).unwrap();
                    assert_eq!(
                        tz.to_offset(Timestamp::from_second(t).unwrap()).seconds(),
                        windows,
                        "{r:?} at {t}"
                    );
                }
            }
        }
    }

    /// A change at 23:59:59.999 shows at the next whole second (TZif holds whole seconds): checked against Windows'
    /// one-rule conversion the second before and the second of each change, in the footer's years.
    #[test]
    fn a_change_at_23_59_59_999_comes_at_the_next_second() {
        let last_millisecond = |mut t: SYSTEMTIME| {
            (t.wMinute, t.wSecond, t.wMilliseconds) = (59, 59, 999);
            t
        };
        let r = tzi(
            180,
            -60,
            last_millisecond(st(2, 6, 3, 23)),
            last_millisecond(st(10, 6, 3, 23)),
        );
        let tz = windows_built(r);
        let windows = |t: i64| static_offset(&tzi_struct(&r), t).unwrap();
        let built = |t: i64| tz.to_offset(Timestamp::from_second(t).unwrap()).seconds();
        for year in [2025, 2050] {
            let from = days_from_civil(year, 1, 1) * 86400;
            let mut changes = 0;
            for hour in (from..from + 365 * 86400).step_by(3600) {
                if windows(hour) == windows(hour + 3600) {
                    continue;
                }
                let (mut a, mut b) = (hour, hour + 3600);
                while b - a > 1 {
                    let mid = a + (b - a) / 2;
                    if windows(mid) == windows(a) {
                        a = mid
                    } else {
                        b = mid
                    }
                }
                assert_eq!(
                    (built(b - 1), built(b)),
                    (windows(b - 1), windows(b)),
                    "{year}: change at {b}"
                );
                changes += 1;
            }
            assert_eq!(changes, 2, "{year}");
        }
    }

    /// On whatever Windows runs the test: every 12th zone it has, and its own zone, built as at start-up and checked
    /// against Windows' own conversion around each change from 1970 to 2040, every 6 hours of those years (shifted
    /// off the hour, to reach changes the build missed), and every hour of 2025 and 2026.
    #[test]
    fn built_zones_agree_with_windows_on_this_machine() {
        let mut infos: Vec<DYNAMIC_TIME_ZONE_INFORMATION> = all().into_iter().step_by(12).collect();
        infos.push(current().unwrap());
        for info in infos.iter().filter(|i| !i.DynamicDaylightTimeDisabled) {
            let tz = zone_from(info).unwrap().tz;
            let check = |t: i64| {
                let built = tz.to_offset(Timestamp::from_second(t).unwrap()).seconds();
                assert_eq!(
                    built,
                    windows_offset(info, t).unwrap(),
                    "{} at {t}",
                    key_name(info)
                );
            };
            for change in tz
                .following(ts("1970-01-01T00:00:00Z"))
                .take_while(|c| c.timestamp() < ts("2040-01-01T00:00:00Z"))
            {
                let t = change.timestamp().as_second();
                check(t - 1);
                check(t);
            }
            let (from, to) = (
                days_from_civil(1970, 1, 1) * 86400,
                days_from_civil(2040, 1, 1) * 86400,
            );
            (from + 1789..to).step_by(6 * 3600).for_each(check);
            let from = days_from_civil(2025, 1, 1) * 86400;
            (from..from + 2 * 365 * 86400).step_by(3600).for_each(check);
        }
        assert!(infos.len() > 10, "{}", infos.len());
    }

    #[test]
    fn local_with_the_switch_off_is_the_keys_fixed_standard_offset() {
        // As .NET's TryGetTimeZone(id, dstDisabled: true) gave for all 144 zones on the recording PC.
        let mut info = current().unwrap();
        if key_name(&info).is_empty() {
            return;
        }
        info.DynamicDaylightTimeDisabled = true;
        let zone = zone_from(&info).unwrap();
        let standard = -find(&key_name(&info)).Bias * 60;
        for s in [
            "2027-01-15T12:00:00Z",
            "2027-07-01T12:00:00Z",
            "1990-07-01T00:00:00Z",
        ] {
            assert_eq!(off(&zone.tz, s), standard, "{s}");
        }
        assert_eq!(zone.id, key_name(&info));
    }

    #[test]
    fn a_zone_without_a_key_uses_windows_one_rule_conversion() {
        let zone = zone_from(&without_key(cet(), false)).unwrap();
        let expected = windows_built(cet());
        for s in [
            "2027-01-15T12:00:00Z",
            "2027-07-01T12:00:00Z",
            "1990-07-01T00:00:00Z",
            "2026-03-29T01:00:00Z",
        ] {
            assert_eq!(off(&zone.tz, s), off(&expected, s), "{s}");
        }
        assert_eq!(zone.id, "Local");
        let mut named = without_key(cet(), false);
        named.StandardName[..4].copy_from_slice(&[
            u16::from(b'T'),
            u16::from(b'e'),
            u16::from(b's'),
            u16::from(b't'),
        ]);
        assert_eq!(zone_from(&named).unwrap().id, "Test");
    }

    /// .NET's fallback when the key gives no zone: the answer's own rule, named by its standard name. The machine's
    /// answer is given a rule and a name its key doesn't have, so the key can't stand in.
    #[test]
    fn the_answers_own_rule_leaves_the_key_out() {
        let mut info = current().unwrap();
        info.Bias += 180;
        info.DynamicDaylightTimeDisabled = false;
        let name: Vec<u16> = "Made Up Time".encode_utf16().collect();
        info.StandardName = [0; 32];
        info.StandardName[..name.len()].copy_from_slice(&name);
        let zone = zone_from_answer(&info).unwrap();
        assert_eq!(zone.id, "Made Up Time");
        for s in [
            "2027-01-15T12:00:00Z",
            "2027-07-01T12:00:00Z",
            "1990-07-01T00:00:00Z",
        ] {
            let t = ts(s).as_second();
            assert_eq!(
                off(&zone.tz, s),
                static_offset(&tzi_struct(&Tzi::from(&info)), t).unwrap(),
                "{s}"
            );
        }
    }

    #[test]
    fn local_zone_agrees_with_windows_now_and_in_july() {
        let info = current().unwrap();
        // With the switch off the zone is .NET's fixed offset (decided), where Windows' conversion still moves.
        if info.DynamicDaylightTimeDisabled {
            return;
        }
        let local = local_zone().unwrap().tz;
        let now = Timestamp::now().as_second();
        assert_eq!(
            local
                .to_offset(Timestamp::from_second(now).unwrap())
                .seconds(),
            windows_offset(&info, now).unwrap()
        );
        let july = ts("2027-07-01T12:00:00Z");
        assert_eq!(
            local.to_offset(july).seconds(),
            windows_offset(&info, july.as_second()).unwrap()
        );
    }

    // A clock time to a moment, as TimeZones.At (.NET's reading of local times).

    fn moment(zone: &LocalZone, clock: &str) -> (bool, Option<Timestamp>) {
        let (skipped, at) = zone.read(wall(clock));
        (skipped, at.map(|z| z.timestamp()))
    }

    #[test]
    fn at_skipped_and_repeated_times_with_a_made_up_rule() {
        let z = zone_from(&without_key(cet(), false)).unwrap();
        // Skipped (spring): moves on an hour, 03:30 at +2.
        assert_eq!(
            moment(&z, "2026-03-29T02:30"),
            (true, Some(ts("2026-03-29T01:30:00Z")))
        );
        assert_eq!(
            z.at(wall("2026-03-29T02:30")).unwrap().to_string(),
            "2026-03-29T03:30:00+02:00[+02:00]"
        );
        // Repeated (autumn): standard time, +1.
        assert_eq!(
            moment(&z, "2026-10-25T02:30"),
            (false, Some(ts("2026-10-25T01:30:00Z")))
        );
        assert_eq!(
            z.at(wall("2026-07-01T12:00:00.25")).unwrap().timestamp(),
            ts("2026-07-01T10:00:00.25Z")
        );
        assert_eq!(
            z.at(wall("2026-12-11T12:00")).unwrap().offset(),
            jiff::tz::offset(1)
        );
    }

    /// With the machine's own key and the switch off: the key's standard offset, both ways (.NET's).
    #[test]
    fn at_with_the_switch_off_uses_the_keys_fixed_offset() {
        let mut info = current().unwrap();
        if key_name(&info).is_empty() {
            return;
        }
        info.DynamicDaylightTimeDisabled = true;
        let z = zone_from(&info).unwrap();
        let standard = i64::from(-find(&key_name(&info)).Bias * 60);
        for clock in ["2026-03-29T02:30", "2026-07-01T12:00", "2026-12-11T12:00"] {
            let expected = TimeZone::UTC.to_timestamp(wall(clock)).unwrap().as_second() - standard;
            assert_eq!(
                moment(&z, clock),
                (false, Some(Timestamp::from_second(expected).unwrap())),
                "{clock}"
            );
        }
    }

    /// Without a key, .NET reads the answer's own rule with its daylight saving even when the switch is off, and
    /// drops the daylight saving only when the rule can't be read (`GetLocalTimeZoneFromWin32Data`).
    #[test]
    fn without_a_key_the_answers_daylight_saving_holds_whatever_the_switch() {
        let z = zone_from(&without_key(cet(), true)).unwrap();
        assert_eq!(off(&z.tz, "2026-07-01T12:00:00Z"), 7200);
        assert_eq!(
            moment(&z, "2026-03-29T02:30"),
            (true, Some(ts("2026-03-29T01:30:00Z")))
        );
        let mut broken = cet();
        broken.daylight_date.wMonth = 13;
        let z = zone_from(&without_key(broken, false)).unwrap();
        assert_eq!(off(&z.tz, "2026-07-01T12:00:00Z"), 3600);
        assert_eq!(
            moment(&z, "2026-07-01T12:00"),
            (false, Some(ts("2026-07-01T11:00:00Z")))
        );
    }

    /// .NET's reading of clock times in zones it made from made-up yearly rules in Windows' own form, recorded from C#
    /// (tests/corpus/zone-local-reading.json, by `CorpusZones.cs`): the offset of each clock time, whether it's skipped,
    /// and `At`'s moment and offset. The rules cover the Dynamic DST kinds the recorded Windows data has (whole years
    /// of daylight saving, January rules that start or end a year, new base offsets between years, a southern rule) and
    /// two it doesn't: negative daylight saving ending on a January rule, and fixed dates.
    #[test]
    fn clock_times_read_as_dotnet_reads_them() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/zone-local-reading.json"
        );
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let date = |v: &serde_json::Value| {
            let f: Vec<u16> = v
                .as_array()
                .unwrap()
                .iter()
                .map(|n| u16::try_from(n.as_u64().unwrap()).unwrap())
                .collect();
            SYSTEMTIME {
                wYear: f[0],
                wMonth: f[1],
                wDayOfWeek: f[2],
                wDay: f[3],
                wHour: f[4],
                wMinute: f[5],
                wSecond: f[6],
                wMilliseconds: f[7],
            }
        };
        let int = |v: &serde_json::Value| i32::try_from(v.as_i64().unwrap()).unwrap();
        let rule = |v: &serde_json::Value| Tzi {
            bias: int(&v["bias"]),
            standard_bias: int(&v["standard_bias"]),
            daylight_bias: int(&v["daylight_bias"]),
            standard_date: date(&v["standard_date"]),
            daylight_date: date(&v["daylight_date"]),
        };
        let mut probes = 0;
        for case in json["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let rules = Rules {
                default: rule(&case["default"]),
                first_year: int(&case["first_year"]),
                years: case["years"].as_array().unwrap().iter().map(rule).collect(),
            };
            let reading = dotnet::Zone::new(&rules);
            let offset = |clock: &jiff::civil::DateTime| {
                reading.local_offset(dotnet::local_ticks(
                    local_secs(clock),
                    clock.subsec_nanosecond(),
                )) / (60 * dotnet::TPS)
            };
            let zone = LocalZone {
                tz: TimeZone::UTC,
                id: String::new(),
                clock: Clock::Rules(dotnet::Zone::new(&rules)),
            };
            for probe in case["probes"].as_array().unwrap() {
                let clock: jiff::civil::DateTime =
                    probe["clock"].as_str().unwrap().parse().unwrap();
                let (skipped, at) = zone.read(clock);
                let at = at.unwrap();
                assert_eq!(
                    (
                        offset(&clock),
                        skipped,
                        at.timestamp(),
                        at.offset().seconds() / 60
                    ),
                    (
                        i64::from(int(&probe["offset"])),
                        probe["skipped"].as_bool().unwrap(),
                        probe["at_utc"]
                            .as_str()
                            .unwrap()
                            .parse::<Timestamp>()
                            .unwrap(),
                        int(&probe["at_offset"]),
                    ),
                    "{name}: {clock}"
                );
                probes += 1;
            }
        }
        assert!(probes > 1000, "{probes}");
    }

    #[test]
    fn at_past_jiffs_last_moment_has_none() {
        let z = zone_from(&without_key(
            tzi(600, 0, SYSTEMTIME::default(), SYSTEMTIME::default()),
            false,
        ))
        .unwrap();
        assert!(z.at(wall("9999-12-31T23:00")).is_none());
        assert!(LocalZone::unknown().at(wall("9999-12-31T23:00")).is_none());
        assert!(LocalZone::unknown().at(wall("9999-12-30T21:00")).is_some());
    }

    #[test]
    fn the_unknown_zone_is_dotnets_last_resort() {
        let zone = LocalZone::unknown();
        assert_eq!(
            (zone.id.as_str(), off(&zone.tz, "2026-07-01T12:00:00Z")),
            ("Local", 0)
        );
        assert_eq!(local_zone_id(&zone.id), "UTC");
    }

    #[test]
    fn windows_ids_take_dotnets_iana_names() {
        assert_eq!(
            iana_id("W. Europe Standard Time").as_deref(),
            Some("Europe/Berlin")
        );
        assert_eq!(
            iana_id("Pacific Standard Time").as_deref(),
            Some("America/Los_Angeles")
        );
        assert_eq!(iana_id("UTC").as_deref(), Some("Etc/UTC"));
        assert_eq!(iana_id("utc").as_deref(), Some("Etc/UTC"));
        // What .NET names the PC's zone when Windows can't say, and IDs ICU would read as separators.
        assert_eq!(iana_id("Local"), None);
        assert_eq!(iana_id(""), None);
        assert_eq!(iana_id("W. Europe Standard Time\\x"), None);
        assert_eq!(iana_id("W. Europe Standard Time\n"), None);
    }

    #[test]
    fn the_local_id_falls_back_to_utc() {
        assert_eq!(local_zone_id("W. Europe Standard Time"), "Europe/Berlin");
        // Windows' own key for UTC is "UTC", which .NET already counts as an IANA name.
        assert_eq!(local_zone_id("UTC"), "UTC");
        assert_eq!(local_zone_id("Local"), "UTC");
    }
}
