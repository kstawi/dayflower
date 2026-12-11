// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.
//
// Parts of this file follow dotnet/runtime v10.0.14 (https://github.com/dotnet/runtime), Copyright (c) .NET
// Foundation and Contributors, under the MIT License; see THIRD-PARTY-NOTICES.md. They are the functions whose
// comments name a .NET source file and its lines.

//! The display language's day and month names and calendar, and the regional format's short date and time patterns,
//! AM/PM and time separator, read where .NET reads them, so the Rust app gets the C# app's text (docs/RUST-PORT.md,
//! question 3, decided 2026-12-10); and the first day of the week, as the C# app reads it.
//!
//! .NET (outside NLS mode) takes everything from Windows' ICU, `icu.dll` (windows-rs binds `icuin.dll` and
//! `icuuc.dll`, which forward every function to it), and, for the user's own locale with user overrides on, the
//! calendar, short date, short time, long time and AM/PM from NLS (`GetLocaleInfoEx`). File references are
//! dotnet/runtime v10.0.14.

use std::ffi::{CStr, CString, c_void};
use std::fmt;
use std::ptr::{null, null_mut};

use dayflower_core::calendar::{CalendarSystem, DateNames};
use jiff::civil::{Date, Weekday};
use windows::System::UserProfile::GlobalizationPreferences;
use windows::Win32::Globalization::{
    self as g, UDateFormatStyle, UDateFormatSymbolType, UErrorCode,
};
use windows::core::{PCSTR, PCWSTR, PSTR};

/// .NET's `CalendarId` numbers, which are Windows' calendar types.
pub mod calendar_id {
    pub const GREGORIAN: u32 = 1;
    pub const GREGORIAN_US: u32 = 2;
    pub const JAPAN: u32 = 3;
    pub const TAIWAN: u32 = 4;
    pub const KOREA: u32 = 5;
    pub const HIJRI: u32 = 6;
    pub const THAI: u32 = 7;
    pub const HEBREW: u32 = 8;
    pub const GREGORIAN_ME_FRENCH: u32 = 9;
    pub const GREGORIAN_ARABIC: u32 = 10;
    pub const GREGORIAN_XLIT_ENGLISH: u32 = 11;
    pub const GREGORIAN_XLIT_FRENCH: u32 = 12;
    pub const PERSIAN: u32 = 22;
    pub const UMALQURA: u32 = 23;
}
use calendar_id::*;

/// What `CultureInfo.DateTimeFormat` gives for one culture, in .NET's shapes: day lists Sunday first, month lists of
/// 13 with an empty last entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CultureDates {
    pub name: String,
    /// `Calendar.ID`.
    pub calendar: u32,
    pub day_names: Vec<String>,
    pub abbreviated_day_names: Vec<String>,
    pub shortest_day_names: Vec<String>,
    pub month_names: Vec<String>,
    pub month_genitive_names: Vec<String>,
    pub abbreviated_month_names: Vec<String>,
    pub abbreviated_month_genitive_names: Vec<String>,
    /// .NET's `InternalGetLeapYearMonthNames`: in the Hebrew calendar, Adar I 6th and Adar II 7th; elsewhere the
    /// month names.
    pub leap_year_month_names: Vec<String>,
    /// In .NET's pattern letters.
    pub short_date_pattern: String,
    pub short_time_pattern: String,
    pub am_designator: String,
    pub pm_designator: String,
    /// What a `:` in a pattern writes, as .NET's `TimeSeparator`.
    pub time_separator: String,
    /// Whether the user's regional settings were read (.NET's `CultureData._bUseOverrides`, and see
    /// [`culture_dates`] for where the Rust app reads them and .NET doesn't).
    pub overrides_applied: bool,
}

impl CultureDates {
    /// Whether times are written on a 24-hour clock: the short time pattern has an `H` (TimeText.cs:17).
    pub fn uses_24_hour(&self) -> bool {
        self.short_time_pattern.contains('H')
    }
}

/// A name .NET refuses: `new CultureInfo(name)` throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CultureNotFound(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamesError {
    /// A calendar Core's `CalendarSystem` has no variant for, by .NET's `CalendarId`. No culture .NET builds has
    /// one; a hand-made `CultureDates` can.
    UnsupportedCalendar(u32),
    /// ICU gave fewer than 7 day or 12 month names.
    MissingNames,
}

impl fmt::Display for NamesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedCalendar(id) => write!(f, "no calendar for .NET calendar {id}"),
            Self::MissingNames => f.write_str("Windows gave fewer than 7 day or 12 month names"),
        }
    }
}

impl std::error::Error for NamesError {}

/// The first day of the week in the user's regional settings, as the C# app reads it
/// (`GlobalizationPreferences.WeekStartsOn`, MainWindow.xaml.cs:68).
///
/// # Errors
///
/// Windows' reason, when it doesn't answer.
pub fn week_start() -> Result<Weekday, String> {
    let day = GlobalizationPreferences::WeekStartsOn().map_err(|e| e.message())?;
    weekday(day.0).ok_or_else(|| format!("Windows gave day of the week {}", day.0))
}

/// Windows' `DayOfWeek` counts from Sunday = 0, as .NET's does: the C# app casts one to the other.
fn weekday(day: i32) -> Option<Weekday> {
    Weekday::from_sunday_zero_offset(i8::try_from(day).ok()?).ok()
}

/// The display language's names, as the C# app gets them from `CultureInfo.CurrentUICulture`.
pub fn display_language_date_names() -> Result<DateNames, NamesError> {
    date_names(&display_language())
}

/// `CultureInfo.CurrentUICulture`, from the user's preferred UI languages (CultureInfo.Windows.cs:20-42).
pub fn display_language() -> CultureDates {
    let user = user_default_locale_name();
    match preferred_ui_languages() {
        // .NET passes the whole list, nulls included: ICU reads it up to the first null, but .NET's 85-character
        // limit counts all of it. A name .NET refuses gives the invariant culture (CultureInfo.cs:244-256).
        Some(list) => culture_dates(&list, user.as_deref()).unwrap_or_else(|_| invariant()),
        None => regional_format(),
    }
}

/// `CultureInfo.CurrentCulture`: the user's regional format, with the settings the user changed.
pub fn regional_format() -> CultureDates {
    match user_default_locale_name() {
        Some(user) => culture_dates(&user, Some(&user)).unwrap_or_else(|_| invariant()),
        None => invariant(),
    }
}

/// Core's names from what .NET gives a culture. The Gregorian variants .NET has (US English, Arabic, French and the
/// transliterated ones) take the Gregorian names, as ICU gives them the "gregorian" calendar's. The Japanese
/// calendar's eras and the Hijri calendar's adjustment are read here, once, as .NET reads them once.
pub fn date_names(dates: &CultureDates) -> Result<DateNames, NamesError> {
    let calendar = match dates.calendar {
        GREGORIAN
        | GREGORIAN_US
        | GREGORIAN_ME_FRENCH
        | GREGORIAN_ARABIC
        | GREGORIAN_XLIT_ENGLISH
        | GREGORIAN_XLIT_FRENCH => CalendarSystem::Gregorian,
        JAPAN => CalendarSystem::Japanese {
            era_starts: japanese_era_starts(),
        },
        TAIWAN => CalendarSystem::Taiwan,
        KOREA => CalendarSystem::Korean,
        HIJRI => CalendarSystem::Hijri {
            adjustment: hijri_adjustment(add_hijri_date().as_deref()),
        },
        THAI => CalendarSystem::ThaiBuddhist,
        HEBREW => CalendarSystem::Hebrew,
        UMALQURA => CalendarSystem::UmAlQura,
        PERSIAN => CalendarSystem::Persian,
        other => return Err(NamesError::UnsupportedCalendar(other)),
    };
    fn first<const N: usize>(list: &[String]) -> Result<[String; N], NamesError> {
        list.get(..N)
            .and_then(|l| l.to_vec().try_into().ok())
            .ok_or(NamesError::MissingNames)
    }
    Ok(DateNames {
        calendar,
        day_names: first(&dates.day_names)?,
        abbreviated_day_names: first(&dates.abbreviated_day_names)?,
        month_names: first(&dates.month_names)?,
        month_genitive_names: first(&dates.month_genitive_names)?,
        abbreviated_month_names: first(&dates.abbreviated_month_names)?,
        abbreviated_month_genitive_names: first(&dates.abbreviated_month_genitive_names)?,
        leap_year_month_names: first(&dates.leap_year_month_names)?,
    })
}

/// The Japanese calendar's era starts as .NET reads them once (JapaneseCalendar.cs:67-79): from Windows' ICU, newest
/// first down to the first era that starts before the calendar's first day, 8 September 1868
/// (JapaneseCalendar.Icu.cs:13-66); .NET's own five eras when ICU fails.
fn japanese_era_starts() -> Vec<Date> {
    icu_japanese_era_starts().unwrap_or_else(|| {
        [
            (2019, 5, 1),
            (1989, 1, 8),
            (1926, 12, 25),
            (1912, 7, 30),
            (1868, 1, 1),
        ]
        .map(|(year, month, day)| jiff::civil::date(year, month, day))
        .to_vec()
    })
}

fn icu_japanese_era_starts() -> Option<Vec<Date>> {
    // .NET reads the era names first and fails without them; one per era up to the latest.
    let names = icu_symbols(&icu_locale("ja-JP", false)?, JAPAN, g::UDAT_ERAS, 0)?;
    let first_day = jiff::civil::date(1868, 9, 8);
    let mut starts = Vec::new();
    // shortcut: when ICU can't say which era is the latest, .NET gets era 0 (645), which starts before the first
    // day, so the list is empty and the calendar writes no dates, as here.
    for era in (0..=latest_japanese_era()).rev() {
        let start = japanese_era_start(era)?;
        if start < first_day {
            break;
        }
        // .NET takes the era's name here, and throws when ICU has none.
        names.get(usize::try_from(era).ok()?)?;
        starts.push(start);
    }
    Some(starts)
}

const JAPANESE_CALENDAR: &CStr = c"ja_JP@calendar=japanese";

/// pal_calendarData.c:542-555 (GetLatestJapaneseEra): the era of the year 9999; 0 on failure.
fn latest_japanese_era() -> i32 {
    let mut status = g::U_ZERO_ERROR;
    // SAFETY: the locale is null-terminated and the calendar is closed before returning.
    unsafe {
        let calendar = g::ucal_open(
            null(),
            0,
            PCSTR(JAPANESE_CALENDAR.as_ptr().cast()),
            g::UCAL_TRADITIONAL,
            &mut status,
        );
        if failed(status) {
            return 0;
        }
        g::ucal_set(calendar, g::UCAL_EXTENDED_YEAR, 9999);
        let era = g::ucal_get(calendar as _, g::UCAL_ERA, &mut status);
        g::ucal_close(calendar);
        if failed(status) { 0 } else { era }
    }
}

/// pal_calendarData.c:563-624 (GetJapaneseEraStartDate): the Gregorian year of the era's year 1, then from 1 January
/// a month at a time until inside the era, then a day at a time back until outside it, and one day forward.
fn japanese_era_start(era: i32) -> Option<Date> {
    let mut status = g::U_ZERO_ERROR;
    let mut found = None;
    // SAFETY: as in `latest_japanese_era`.
    let year = unsafe {
        let calendar = g::ucal_open(
            null(),
            0,
            PCSTR(JAPANESE_CALENDAR.as_ptr().cast()),
            g::UCAL_TRADITIONAL,
            &mut status,
        );
        if failed(status) {
            return None;
        }
        let era_of = |status: &mut UErrorCode| g::ucal_get(calendar as _, g::UCAL_ERA, status);
        g::ucal_set(calendar, g::UCAL_ERA, era);
        g::ucal_set(calendar, g::UCAL_YEAR, 1);
        let year = g::ucal_get(calendar as _, g::UCAL_EXTENDED_YEAR, &mut status);
        if failed(status) {
            g::ucal_close(calendar);
            return None;
        }
        g::ucal_set(calendar, g::UCAL_MONTH, 0);
        g::ucal_set(calendar, g::UCAL_DATE, 1);
        'months: for _ in 0..=12 {
            if failed(status) {
                break;
            }
            if era_of(&mut status) == era {
                for _ in 0..31 {
                    if failed(status) {
                        break;
                    }
                    g::ucal_add(calendar, g::UCAL_DATE, -1, &mut status);
                    if era_of(&mut status) != era && !failed(status) {
                        g::ucal_add(calendar, g::UCAL_DATE, 1, &mut status);
                        let month = g::ucal_get(calendar as _, g::UCAL_MONTH, &mut status) + 1;
                        let day = g::ucal_get(calendar as _, g::UCAL_DATE, &mut status);
                        found = (!failed(status)).then_some((month, day));
                        break 'months;
                    }
                }
            }
            g::ucal_add(calendar, g::UCAL_MONTH, 1, &mut status);
        }
        g::ucal_close(calendar);
        year
    };
    let (month, day) = found?;
    // .NET's `new DateTime(year, month, day)`.
    Date::new(
        year.try_into().ok()?,
        month.try_into().ok()?,
        day.try_into().ok()?,
    )
    .ok()
}

/// The user's `AddHijriDate` setting, read where .NET reads it (HijriCalendar.Win32.cs:40-77): `None` without the key,
/// the value or a text value (.NET's `ToString()` of a number or a list never starts with the value's name, so they
/// give 0 too).
fn add_hijri_date() -> Option<String> {
    registry_text(r"Control Panel\International", "AddHijriDate")
}

/// A text value of a key under `HKEY_CURRENT_USER`, as .NET's `RegistryKey.GetValue` gives it: the stored text less
/// one closing null, and for an expandable one, the text up to its first null with environment variables expanded
/// (`Environment.ExpandEnvironmentVariables`, which hands Windows' `ExpandEnvironmentStringsW` the text).
fn registry_text(key: &str, value: &str) -> Option<String> {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_EXPAND_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ,
        RRF_RT_REG_SZ, RegGetValueW,
    };
    let (key, value) = (wide(key), wide(value));
    let mut kind = REG_VALUE_TYPE(0);
    let mut read = |buffer: Option<&mut [u16]>, bytes: &mut u32| {
        // SAFETY: the names are null-terminated, and `bytes` is the buffer's length in bytes when there is one.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                // Unexpanded, so the size Windows reports is the stored one.
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
                Some(&raw mut kind),
                buffer.map(|b| b.as_mut_ptr().cast()),
                Some(&raw mut *bytes),
            )
        }
        .is_ok()
    };
    let mut bytes = 0;
    if !read(None, &mut bytes) {
        return None;
    }
    let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
    if !read(Some(&mut buffer), &mut bytes) {
        return None;
    }
    buffer.truncate(bytes as usize / 2);
    if buffer.last() == Some(&0) {
        buffer.pop();
    }
    if kind != REG_EXPAND_SZ {
        return Some(String::from_utf16_lossy(&buffer));
    }
    // Windows reads the text up to its first null, as it reads .NET's string.
    buffer.push(0);
    // SAFETY: `buffer` is null-terminated; the first call asks for the length, the second gets a buffer of it.
    unsafe {
        let length = ExpandEnvironmentStringsW(PCWSTR(buffer.as_ptr()), None);
        let mut expanded = vec![0u16; length as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(buffer.as_ptr()), Some(&mut expanded));
        (written > 0 && written <= length).then(|| until_nul(&expanded))
    }
}

/// .NET's reading of `AddHijriDate` (HijriCalendar.Win32.cs:40-77): text starting with "AddHijriDate" in any letter
/// case; exactly that is -1, otherwise the rest read as `int.TryParse` reads it (white space around it, a leading
/// sign, trailing nulls), counted only from -2 to 2. Anything else is 0.
fn hijri_adjustment(value: Option<&str>) -> i8 {
    const NAME: &str = "AddHijriDate";
    let Some(text) = value else {
        return 0;
    };
    // OrdinalIgnoreCase over the first 12 characters. Of the letters outside ASCII, only 'ı' and 'ſ' uppercase to
    // ASCII ones, and .NET doesn't match 'ı' with 'i' (measured), so ASCII's case is the whole rule here.
    if !text
        .get(..NAME.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(NAME))
    {
        return 0;
    }
    let rest = &text[NAME.len()..];
    if rest.is_empty() {
        return -1;
    }
    // Number.Parsing: .NET's white space is U+0009 to U+000D and U+0020; nulls may only end the text.
    let white = |c: char| matches!(c, '\t'..='\r' | ' ');
    let number = rest.trim_end_matches('\0').trim_matches(white);
    let (negative, digits) = match number.as_bytes().first() {
        Some(b'-') => (true, &number[1..]),
        Some(b'+') => (false, &number[1..]),
        _ => (false, number),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    // Leading zeros are fine; a number past -2..2 counts as 0, as one too long for an int does.
    let digits = digits.trim_start_matches('0');
    match digits {
        "" => 0,
        "1" | "2" => {
            let n = i8::try_from(digits.as_bytes()[0] - b'0').unwrap_or(0);
            if negative { -n } else { n }
        }
        _ => 0,
    }
}

/// What `new CultureInfo(name, useUserOverride).DateTimeFormat` gives. `user_locale` is `None` for no user overrides,
/// or the user's locale name (.NET's `CultureInfo.UserDefaultLocaleName`) for overrides, which .NET applies only when
/// `name` is that locale as ICU spells it.
///
/// Decided by the project owner on 2026-12-11 (docs/RUST-PORT.md, section 8): the user's settings also apply when
/// `name` as given is the user's locale and ICU spells it differently, which happens for Valencian Catalan
/// (`ca-ES-valencia`, ICU's `ca-ES-VALENCIA`) and the alternate sorts (`es-ES_tradnl`, ICU's
/// `es-ES@collation=tradnl`). .NET uses those formats' defaults instead. Every NLS read then takes Windows' own
/// name, since NLS doesn't take ICU's spelling of an alternate sort.
pub fn culture_dates(
    name: &str,
    user_locale: Option<&str>,
) -> Result<CultureDates, CultureNotFound> {
    culture_dates_in(name, user_locale, None)
}

/// [`culture_dates`], in `calendar` when one is given, as .NET's `DateTimeFormat.Calendar` set by hand gives its
/// names (the measurements set it to reach every calendar).
pub(crate) fn culture_dates_in(
    name: &str,
    user_locale: Option<&str>,
    calendar: Option<u32>,
) -> Result<CultureDates, CultureNotFound> {
    // CultureData.cs:669-672 and 798-804.
    if name.is_empty() || name.eq_ignore_ascii_case("und") || name == "C" || name == "c" {
        return Ok(invariant());
    }
    let not_found = || CultureNotFound(name.to_owned());
    // shortcut: .NET's fallback for old names such as zh-CHS (InitCompatibilityCultureData) isn't mirrored; add it if
    // a Windows display language or locale ever needs it.
    let real = valid_culture_name(name).ok_or_else(not_found)?;
    // CultureData.Icu.cs:146-150 and pal_locale.c:199-213: ICU's canonical name, '_' written as '-', is the name
    // every later call gets.
    let windows = icu_locale(&real, true)
        .ok_or_else(not_found)?
        .to_str()
        .map_err(|_| not_found())?
        .replace('_', "-");
    let locale = icu_locale(&windows, false).ok_or_else(not_found)?;
    // CultureData.Windows.cs:152: an exact comparison of ICU's spelling with Windows'; and the decided difference
    // above. The name NLS gets is Windows' either way (.NET passes ICU's spelling, the same whenever it applies
    // overrides: a name with '@' or '--' never equals Windows' own).
    let given = name.split('\0').next().unwrap_or_default();
    let nls_name = user_locale.filter(|&user| user == windows || user == given);
    let overrides = nls_name.is_some();

    let calendar = calendar.unwrap_or_else(|| default_calendar(nls_name, &locale));
    let symbols = |kind, start| icu_symbols(&locale, calendar, kind, start);
    // CalendarData.Icu.cs:367-398: 13 month names, the last empty; Hebrew's leap month comes off the end.
    let months = |kind| {
        symbols(kind, 0).map(|mut list| {
            if list.len() == 12 {
                list.push(String::new());
            }
            let leap = (list.len() > 13).then(|| list[13].clone());
            list.truncate(13);
            (list, leap)
        })
    };
    let fallback = |list: Option<Vec<String>>, invariant: &[&str]| {
        list.unwrap_or_else(|| invariant.iter().map(|s| (*s).to_owned()).collect())
    };

    let mut month_names = months(g::UDAT_STANDALONE_MONTHS);
    let mut leap_year_month_names = None;
    if calendar == HEBREW
        && let Some((list, Some(leap))) = &mut month_names
    {
        // CalendarData.Icu.cs:59-72: ICU lists Adar I 6th and Adar 7th, and Adar II 14th.
        let mut leap_year = list.clone();
        leap_year[6] = leap.clone();
        leap_year_month_names = Some(leap_year);
        list[5] = list[6].clone();
        list[6] = leap.clone();
    }
    let month_names = fallback(month_names.map(|m| m.0), &INVARIANT_MONTHS);
    // CalendarData.cs:154-155.
    let leap_year_month_names = leap_year_month_names
        .filter(|list| !list[0].is_empty())
        .unwrap_or_else(|| month_names.clone());
    let abbreviated_month_names = fallback(
        months(g::UDAT_STANDALONE_SHORT_MONTHS).map(|m| m.0),
        &INVARIANT_ABBREVIATED_MONTHS,
    );
    // CalendarData.cs:150-153: no genitive names means the plain ones.
    let genitive = |list: Option<(Vec<String>, Option<String>)>, plain: &Vec<String>| match list {
        Some((list, _)) if list.first().is_some_and(|f| !f.is_empty()) => list,
        _ => plain.clone(),
    };
    let month_genitive_names = genitive(months(g::UDAT_MONTHS), &month_names);
    let abbreviated_month_genitive_names =
        genitive(months(g::UDAT_SHORT_MONTHS), &abbreviated_month_names);

    let mut short_date_pattern =
        icu_short_date_pattern(&locale).unwrap_or_else(|| "MM/dd/yyyy".to_owned());
    let mut short_time_pattern = to_dotnet_time_pattern(&icu_time_pattern(&locale, g::UDAT_SHORT));
    let (mut am, mut pm) = (icu_am_pm(&locale, 0), icu_am_pm(&locale, 1));
    // CultureData.cs:1952-1978 (TimeSeparator): ICU's long (medium) time pattern without overrides.
    let mut long_time_pattern = to_dotnet_time_pattern(&icu_time_pattern(&locale, g::UDAT_MEDIUM));
    if let Some(nls_name) = nls_name {
        // CalendarData.Windows.cs:45-61: the user's short date comes first when the user's calendar is this one.
        let (nls_calendar, nls_locale) = normalize_calendar(calendar, nls_name);
        if nls_int(&nls_locale, g::LOCALE_ICALENDARTYPE) == nls_calendar
            && let Some(user) = nls_string(Some(&nls_locale), g::LOCALE_SSHORTDATE)
        {
            short_date_pattern = reescape(&user);
        }
        // CultureData.Windows.cs:207-230: the user's short time as Windows gives it, not re-escaped.
        short_time_pattern = nls_string(Some(nls_name), g::LOCALE_SSHORTTIME).unwrap_or_default();
        // CultureData.cs:1350-1356 and 2321-2330.
        am = nls_string(Some(nls_name), g::LOCALE_S1159).unwrap_or_default();
        pm = nls_string(Some(nls_name), g::LOCALE_S2359).unwrap_or_default();
        // CultureData.Nls.cs:94-99: the user's long time, re-escaped. When it's empty, .NET's fallback (the first of
        // `LongTimes`, CultureData.Windows.cs:207-230) is the same read without re-escaping, so empty too.
        long_time_pattern =
            reescape(&nls_string(Some(nls_name), g::LOCALE_STIMEFORMAT).unwrap_or_default());
    }
    let name = dotnet_name(&windows, &locale);
    // CultureData.cs:1959-1963: fr-CA's "HH 'h' mm 'min' ss 's'" has no separator to find.
    let time_separator = if name == "fr-CA" {
        ":".to_owned()
    } else {
        time_separator(&long_time_pattern)
    };

    Ok(CultureDates {
        name,
        calendar,
        day_names: fallback(symbols(g::UDAT_STANDALONE_WEEKDAYS, 1), &INVARIANT_DAYS),
        abbreviated_day_names: fallback(
            symbols(g::UDAT_STANDALONE_SHORT_WEEKDAYS, 1),
            &INVARIANT_ABBREVIATED_DAYS,
        ),
        // pal_calendarData.c:516-521 with configure.cmake:1-25: .NET's Windows build doesn't define
        // HAVE_UDAT_STANDALONE_SHORTER_WEEKDAYS, so it takes the narrow names ("S", not "Su").
        shortest_day_names: fallback(
            symbols(g::UDAT_STANDALONE_NARROW_WEEKDAYS, 1),
            &INVARIANT_SHORTEST_DAYS,
        ),
        month_names,
        month_genitive_names,
        abbreviated_month_names,
        abbreviated_month_genitive_names,
        leap_year_month_names,
        short_date_pattern,
        short_time_pattern,
        am_designator: am,
        pm_designator: pm,
        time_separator,
        overrides_applied: overrides,
    })
}

const INVARIANT_DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const INVARIANT_ABBREVIATED_DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const INVARIANT_SHORTEST_DAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
const INVARIANT_MONTHS: [&str; 13] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
    "",
];
const INVARIANT_ABBREVIATED_MONTHS: [&str; 13] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "",
];

/// The invariant culture's fixed data (CalendarData.cs:57-95, CultureData.cs:617-622).
fn invariant() -> CultureDates {
    let list = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    CultureDates {
        name: String::new(),
        calendar: GREGORIAN,
        day_names: list(&INVARIANT_DAYS),
        abbreviated_day_names: list(&INVARIANT_ABBREVIATED_DAYS),
        shortest_day_names: list(&INVARIANT_SHORTEST_DAYS),
        month_names: list(&INVARIANT_MONTHS),
        month_genitive_names: list(&INVARIANT_MONTHS),
        abbreviated_month_names: list(&INVARIANT_ABBREVIATED_MONTHS),
        abbreviated_month_genitive_names: list(&INVARIANT_ABBREVIATED_MONTHS),
        leap_year_month_names: list(&INVARIANT_MONTHS),
        short_date_pattern: "MM/dd/yyyy".to_owned(),
        short_time_pattern: "HH:mm".to_owned(),
        am_designator: "AM".to_owned(),
        pm_designator: "PM".to_owned(),
        time_separator: ":".to_owned(),
        overrides_applied: false,
    }
}

/// CultureData.Icu.cs:617-663 (IsValidCultureName), with 127-132: an alternate sort after '_' goes to ICU as a
/// collation keyword.
fn valid_culture_name(name: &str) -> Option<String> {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() == 1 || chars.len() > 85 {
        return None;
    }
    let mut underscore = None;
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_alphanumeric() || c == '\0' {
            continue;
        }
        if !matches!(c, '_' | '-')
            || i == 0
            || i == chars.len() - 1
            || matches!(chars[i - 1], '_' | '-')
        {
            return None;
        }
        if c == '_' {
            if underscore.is_some() {
                return None;
            }
            underscore = Some(i);
        }
        // shortcut: BCP 47 extensions (-u-, -t-) aren't carried into the .NET name; Windows locale names have none.
    }
    Some(match underscore {
        Some(i) => format!("{}@collation={}", &name[..i], &name[i + 1..]),
        None => name.to_owned(),
    })
}

/// `CultureInfo.Name`: CultureData.Icu.cs:33-107 (NormalizeCultureName) for names without BCP 47 extensions, "--" as
/// "-" and from '@' only a collation, written as "_name" (8 letters at most); 162-167 keep that collation only for a
/// culture without a country (ICU's `uloc_getCountry`, pal_localeStringData.c:126-142).
fn dotnet_name(windows: &str, locale: &CStr) -> String {
    let (base, keywords) = windows.split_once('@').unwrap_or((windows, ""));
    let mut name = base.replace("--", "-");
    let mut country = [0u8; CAPACITY];
    let mut status = g::U_ZERO_ERROR;
    // SAFETY: `locale` is null-terminated and the buffer as long as given.
    let country_length = unsafe {
        g::uloc_getCountry(
            PCSTR(locale.as_ptr().cast()),
            PSTR(country.as_mut_ptr()),
            CAPACITY as i32,
            &mut status,
        )
    };
    if let Some(i) = keywords.find("collation=").filter(|_| country_length <= 0) {
        let value = keywords[i + "collation=".len()..]
            .split(';')
            .next()
            .unwrap_or_default();
        name.push('_');
        name.extend(value.chars().take(8));
    }
    name
}

const CAPACITY: usize = 157; // ULOC_FULLNAME_CAPACITY

fn failed(status: UErrorCode) -> bool {
    status.0 > 0
}

/// pal_locale.c:31-95 (GetLocale): the name up to its first null, ASCII without '/', through `uloc_canonicalize` or
/// `uloc_getName`, refused when its language part doesn't fit ICU's limit.
fn icu_locale(name: &str, canonicalize: bool) -> Option<CString> {
    let mut input = Vec::with_capacity(CAPACITY);
    for c in name.chars().take(CAPACITY - 1) {
        if c == '\0' {
            break;
        }
        if !c.is_ascii() || c == '/' {
            return None;
        }
        input.push(c as u8);
    }
    input.push(0);
    let mut out = [0u8; CAPACITY];
    let mut status = g::U_ZERO_ERROR;
    let mut language = [0u8; 12]; // ULOC_LANG_CAPACITY
    // SAFETY: `input` is null-terminated and both outputs are as long as the capacities given.
    let length = unsafe {
        let length = if canonicalize {
            g::uloc_canonicalize(
                PCSTR(input.as_ptr()),
                PSTR(out.as_mut_ptr()),
                CAPACITY as i32,
                &mut status,
            )
        } else {
            g::uloc_getName(
                PCSTR(input.as_ptr()),
                PSTR(out.as_mut_ptr()),
                CAPACITY as i32,
                &mut status,
            )
        };
        if !failed(status) {
            g::uloc_getLanguage(
                PCSTR(input.as_ptr()),
                PSTR(language.as_mut_ptr()),
                12,
                &mut status,
            );
        }
        length
    };
    // U_STRING_NOT_TERMINATED_WARNING is -124.
    if failed(status) || status.0 == -124 {
        return None;
    }
    CString::new(&out[..usize::try_from(length).ok()?.min(CAPACITY - 1)]).ok()
}

/// .NET's default calendar for the culture: ICU's preferred one (pal_calendarData.c:115-140), or with user overrides
/// (`nls_name`) the user's (CalendarData.Windows.cs:356-396); one .NET has no class for is the Gregorian
/// (CultureInfo.cs:785-816).
fn default_calendar(nls_name: Option<&str>, locale: &CStr) -> u32 {
    let mut calendars = icu_calendars(locale);
    if let Some(nls_name) = nls_name {
        let user = nls_int(nls_name, g::LOCALE_ICALENDARTYPE);
        if user != 0 && user != calendars[0] {
            match calendars[1..].iter().position(|&c| c == user) {
                Some(i) => calendars.swap(0, i + 1),
                None => calendars.insert(0, user),
            }
        }
    }
    // shortcut: .NET's zh-TW fix only ever adds Taiwan as the second calendar, so it can't change the default.
    match calendars[0] {
        c @ (GREGORIAN..=GREGORIAN_XLIT_FRENCH | PERSIAN | UMALQURA) => c,
        _ => GREGORIAN,
    }
}

/// The calendars ICU lists for the locale, preferred first, that .NET knows; Gregorian if none (CalendarData.Icu.cs:86-112).
fn icu_calendars(locale: &CStr) -> Vec<u32> {
    let mut status = g::U_ZERO_ERROR;
    let mut calendars = Vec::new();
    // SAFETY: `locale` is null-terminated; the enumeration is closed before returning, and each name is read before
    // the next call.
    unsafe {
        let list = g::ucal_getKeywordValuesForLocale(
            PCSTR(c"calendar".as_ptr().cast()),
            PCSTR(locale.as_ptr().cast()),
            1,
            &mut status,
        );
        let count = g::uenum_count(list, &mut status);
        for _ in 0..count {
            let mut length = 0;
            let name = g::uenum_next(list, &mut length, &mut status);
            if !failed(status) && !name.is_null() {
                let name = CStr::from_ptr(name.0.cast())
                    .to_string_lossy()
                    .to_ascii_lowercase();
                let id = match name.as_str() {
                    "gregorian" => GREGORIAN,
                    "japanese" => JAPAN,
                    "buddhist" => THAI,
                    "hebrew" => HEBREW,
                    "dangi" => KOREA,
                    "persian" => PERSIAN,
                    "islamic" => HIJRI,
                    "islamic-umalqura" => UMALQURA,
                    "roc" => TAIWAN,
                    _ => continue,
                };
                calendars.push(id);
            }
        }
        g::uenum_close(list);
    }
    calendars.truncate(23);
    if calendars.is_empty() {
        calendars.push(GREGORIAN);
    }
    calendars
}

/// pal_calendarData.c:36-76 (GetCalendarName).
fn icu_calendar_name(calendar: u32) -> &'static CStr {
    match calendar {
        JAPAN => c"japanese",
        THAI => c"buddhist",
        HEBREW => c"hebrew",
        KOREA => c"dangi",
        PERSIAN => c"persian",
        HIJRI => c"islamic",
        UMALQURA => c"islamic-umalqura",
        TAIWAN => c"roc",
        _ => c"gregorian",
    }
}

fn until_nul(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// pal_calendarData.c:295-362 (EnumSymbols): the symbols of one kind, from index `start`, of a default date format
/// for the locale with its calendar set to `calendar`.
fn icu_symbols(
    locale: &CStr,
    calendar: u32,
    kind: UDateFormatSymbolType,
    start: i32,
) -> Option<Vec<String>> {
    let mut status = g::U_ZERO_ERROR;
    // SAFETY: every string passed is null-terminated, buffers are as long as the lengths given, and the format and
    // calendar are closed before returning.
    unsafe {
        let format = g::udat_open(
            g::UDAT_DEFAULT,
            g::UDAT_DEFAULT,
            PCSTR(locale.as_ptr().cast()),
            null(),
            0,
            null(),
            0,
            &mut status,
        );
        if failed(status) {
            return None;
        }
        let mut with_calendar = [0u8; CAPACITY];
        let bytes = locale.to_bytes();
        let n = bytes.len().min(CAPACITY - 1);
        with_calendar[..n].copy_from_slice(&bytes[..n]);
        g::uloc_setKeywordValue(
            PCSTR(c"calendar".as_ptr().cast()),
            PCSTR(icu_calendar_name(calendar).as_ptr().cast()),
            PSTR(with_calendar.as_mut_ptr()),
            CAPACITY as i32,
            &mut status,
        );
        let ucal = g::ucal_open(
            null(),
            0,
            PCSTR(with_calendar.as_ptr()),
            g::UCAL_DEFAULT,
            &mut status,
        );
        if failed(status) {
            g::udat_close(format);
            return None;
        }
        g::udat_setCalendar(format, ucal as *const *const c_void);
        let count = g::udat_countSymbols(format as _, kind);
        let mut symbols = Vec::new();
        let mut i = start;
        while !failed(status) && i < count {
            let mut ignore = g::U_ZERO_ERROR;
            let length = g::udat_getSymbols(format as _, kind, i, null_mut(), 0, &mut ignore) + 1;
            let mut buffer = vec![0u16; usize::try_from(length).unwrap_or(1)];
            g::udat_getSymbols(
                format as _,
                kind,
                i,
                buffer.as_mut_ptr(),
                length,
                &mut status,
            );
            if !failed(status) {
                symbols.push(until_nul(&buffer));
            }
            i += 1;
        }
        g::udat_close(format);
        g::ucal_close(ucal);
        (!failed(status)).then_some(symbols)
    }
}

/// pal_calendarData.c:215-246: ICU's pattern for a date style (no time).
fn icu_date_pattern(locale: &CStr, style: UDateFormatStyle) -> Option<String> {
    let mut status = g::U_ZERO_ERROR;
    // SAFETY: as in `icu_symbols`.
    unsafe {
        let format = g::udat_open(
            g::UDAT_NONE,
            style,
            PCSTR(locale.as_ptr().cast()),
            null(),
            0,
            null(),
            0,
            &mut status,
        );
        if failed(status) {
            return None;
        }
        let mut ignore = g::U_ZERO_ERROR;
        let length = g::udat_toPattern(format as _, 0, null_mut(), 0, &mut ignore) + 1;
        let mut buffer = vec![0u16; usize::try_from(length).unwrap_or(1)];
        g::udat_toPattern(format as _, 0, buffer.as_mut_ptr(), length, &mut status);
        g::udat_close(format);
        (!failed(status)).then(|| until_nul(&buffer))
    }
}

/// pal_calendarData.c:255-286: ICU's best pattern for a skeleton.
fn icu_best_pattern(locale: &CStr, skeleton: &str) -> Option<String> {
    let skeleton: Vec<u16> = skeleton.encode_utf16().chain([0]).collect();
    let mut status = g::U_ZERO_ERROR;
    // SAFETY: as in `icu_symbols`.
    unsafe {
        let generator = g::udatpg_open(PCSTR(locale.as_ptr().cast()), &mut status);
        if failed(status) {
            return None;
        }
        let mut ignore = g::U_ZERO_ERROR;
        let length =
            g::udatpg_getBestPattern(generator, skeleton.as_ptr(), -1, null_mut(), 0, &mut ignore)
                + 1;
        let mut buffer = vec![0u16; usize::try_from(length).unwrap_or(1)];
        g::udatpg_getBestPattern(
            generator,
            skeleton.as_ptr(),
            -1,
            buffer.as_mut_ptr(),
            length,
            &mut status,
        );
        g::udatpg_close(generator);
        (!failed(status)).then(|| until_nul(&buffer))
    }
}

/// `ShortDatePattern` without user overrides: ICU's short, medium and "yMd" patterns must all be found, or .NET
/// takes the invariant culture's (pal_calendarData.c:495-499, CalendarData.Icu.cs:140-164); the first is the short
/// one in .NET's letters with a two-digit year widened to four.
fn icu_short_date_pattern(locale: &CStr) -> Option<String> {
    let short = icu_date_pattern(locale, g::UDAT_SHORT)?;
    icu_date_pattern(locale, g::UDAT_MEDIUM)?;
    icu_best_pattern(locale, "yMd")?;
    Some(widen_two_digit_year(&to_dotnet_date_pattern(&short)))
}

/// pal_locale.c:288-301: ICU's short (`UDAT_SHORT`) or long (`UDAT_MEDIUM`) time pattern, read into .NET's
/// 100-character buffer; empty on failure (CultureData.Icu.cs:300-333).
fn icu_time_pattern(locale: &CStr, style: UDateFormatStyle) -> String {
    let mut status = g::U_ZERO_ERROR;
    let mut buffer = [0u16; 100];
    // SAFETY: as in `icu_symbols`.
    unsafe {
        let format = g::udat_open(
            style,
            g::UDAT_NONE,
            PCSTR(locale.as_ptr().cast()),
            null(),
            0,
            null(),
            0,
            &mut status,
        );
        g::udat_toPattern(format as _, 0, buffer.as_mut_ptr(), 100, &mut status);
        g::udat_close(format);
    }
    if failed(status) {
        String::new()
    } else {
        until_nul(&buffer)
    }
}

/// pal_localeStringData.c:65-75: AM (0) or PM (1) from a default date format; empty on failure.
fn icu_am_pm(locale: &CStr, index: i32) -> String {
    let mut status = g::U_ZERO_ERROR;
    let mut buffer = [0u16; 100];
    // SAFETY: as in `icu_symbols`.
    unsafe {
        let format = g::udat_open(
            g::UDAT_DEFAULT,
            g::UDAT_DEFAULT,
            PCSTR(locale.as_ptr().cast()),
            null(),
            0,
            null(),
            0,
            &mut status,
        );
        g::udat_getSymbols(
            format as _,
            g::UDAT_AM_PMS,
            index,
            buffer.as_mut_ptr(),
            100,
            &mut status,
        );
        g::udat_close(format);
    }
    if failed(status) {
        String::new()
    } else {
        until_nul(&buffer)
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// CultureData.Nls.cs:17-30: a 530-character buffer read to its first null; `None` for the user's default locale.
fn nls_string(locale: Option<&str>, lctype: u32) -> Option<String> {
    let name = locale.map(wide);
    let mut buffer = [0u16; 530];
    // SAFETY: the name is null-terminated or null (the user's default locale).
    let n = unsafe {
        g::GetLocaleInfoEx(
            name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())),
            lctype,
            Some(&mut buffer),
        )
    };
    (n > 0).then(|| until_nul(&buffer))
}

/// CultureData.Nls.cs:32-38: a number, 0 when the call fails.
fn nls_int(locale: &str, lctype: u32) -> u32 {
    let name = wide(locale);
    let mut buffer = [0u16; 4];
    // SAFETY: the name is null-terminated; LOCALE_RETURN_NUMBER writes one 4-byte number.
    unsafe {
        g::GetLocaleInfoEx(
            PCWSTR(name.as_ptr()),
            lctype | g::LOCALE_RETURN_NUMBER,
            Some(&mut buffer),
        )
    };
    u32::from(buffer[0]) | (u32::from(buffer[1]) << 16)
}

/// CalendarData.Nls.cs:32-51: whether Windows names the calendar in the locale.
fn nls_has_calendar(locale: &str, calendar: u32) -> bool {
    let name = wide(locale);
    let mut buffer = [0u16; 80];
    // SAFETY: the name is null-terminated and the buffer as long as given.
    unsafe {
        g::GetCalendarInfoEx(
            PCWSTR(name.as_ptr()),
            calendar,
            PCWSTR::null(),
            g::CAL_SCALNAME,
            Some(&mut buffer),
            None,
        ) > 0
    }
}

/// CalendarData.Windows.cs:161-236 (NormalizeCalendarId) for the calendars a culture can have: Windows may lack US
/// English Gregorian for a locale, or the Taiwan calendar.
fn normalize_calendar(calendar: u32, locale: &str) -> (u32, String) {
    match calendar {
        GREGORIAN_US if !nls_has_calendar(locale, GREGORIAN_US) => {
            if nls_has_calendar("fa-IR", GREGORIAN_US) {
                (GREGORIAN_US, "fa-IR".to_owned())
            } else {
                (GREGORIAN, "en-US".to_owned())
            }
        }
        TAIWAN if !nls_has_calendar("zh-TW", TAIWAN) => (GREGORIAN, locale.to_owned()),
        _ => (calendar, locale.to_owned()),
    }
}

/// CultureData.Nls.cs:203-266 (ReescapeWin32String): `''` inside quotes becomes `\'`, and `\` becomes `\\`.
fn reescape(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut in_quote = false;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\'' if in_quote && chars.get(i + 1) == Some(&'\'') => {
                out.push_str("\\'");
                i += 1;
            }
            '\'' => {
                in_quote = !in_quote;
                out.push('\'');
            }
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

fn run(chars: &[char], i: &mut usize, c: char) -> usize {
    let start = *i;
    while *i < chars.len() && chars[*i] == c {
        *i += 1;
    }
    *i - start
}

/// CalendarData.Icu.cs:261-340 (NormalizeDatePattern): ICU's date letters in .NET's. A weekday (E, e, c) becomes
/// `ddd` or `dddd`, so it counts as a `d`; quoted text is kept as it is.
pub fn to_dotnet_date_pattern(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 4);
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\'' => {
                out.push('\'');
                i += 1;
                while i < chars.len() {
                    let c = chars[i];
                    i += 1;
                    out.push(c);
                    if c == '\'' {
                        break;
                    }
                }
            }
            c @ ('E' | 'e' | 'c') => {
                let n = run(&chars, &mut i, c);
                out.extend(std::iter::repeat_n('d', if n > 4 { 3 } else { n.max(3) }));
            }
            c @ ('L' | 'M') => {
                let n = run(&chars, &mut i, c);
                out.extend(std::iter::repeat_n('M', if n > 4 { 3 } else { n }));
            }
            'G' => {
                run(&chars, &mut i, 'G');
                out.push('g');
            }
            'y' => {
                let n = run(&chars, &mut i, 'y');
                out.extend(std::iter::repeat_n('y', if n == 1 { 4 } else { n }));
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// CalendarData.Icu.cs:170-251 (FixDefaultShortDatePattern), for the first pattern: its first unquoted `yy`, when
/// exactly two, becomes `yyyy`.
pub fn widen_two_digit_year(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    if chars.len() > 100 {
        return pattern.to_owned();
    }
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' {
            loop {
                i += 1;
                if i >= chars.len() || chars[i] == '\'' {
                    break;
                }
            }
            if i >= chars.len() {
                return pattern.to_owned();
            }
        } else if chars[i] == 'y' {
            break;
        }
        i += 1;
    }
    if i + 1 >= chars.len() || chars[i + 1] != 'y' || chars.get(i + 2) == Some(&'y') {
        return pattern.to_owned();
    }
    chars[..i]
        .iter()
        .chain(['y'; 4].iter())
        .chain(chars[i + 2..].iter())
        .collect()
}

/// CultureData.Icu.cs:365-450 (ConvertIcuTimeFormatString): keeps H, h, m and s, writes the first day period (a, b,
/// B) as `tt`, drops every other ASCII letter (so ICU's `k` and `K` hours vanish), and keeps quoted text.
pub fn to_dotnet_time_pattern(icu: &str) -> String {
    fn quote_pair(chars: &[char], i: &mut usize, out: &mut String) -> bool {
        if chars.get(*i + 1) == Some(&'\'') {
            out.push_str("\\'");
            *i += 1;
            true
        } else {
            out.push('\'');
            false
        }
    }
    let chars: Vec<char> = icu.chars().collect();
    let mut out = String::with_capacity(icu.len());
    let mut am_pm = false;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => out.push_str("\\\\"),
            '\'' => {
                if !quote_pair(&chars, &mut i, &mut out) {
                    i += 1;
                    while i < chars.len() {
                        let c = chars[i];
                        if c == '\'' {
                            if quote_pair(&chars, &mut i, &mut out) {
                                i += 1;
                                continue;
                            }
                            break;
                        }
                        if c == '\\' {
                            out.push('\\');
                        }
                        out.push(c);
                        i += 1;
                    }
                }
            }
            c @ ('H' | 'h' | 'm' | 's') => out.push(c),
            'a' | 'b' | 'B' => {
                if !am_pm {
                    am_pm = true;
                    out.push_str("tt");
                }
            }
            c if !c.is_ascii_alphabetic() => out.push(c),
            _ => {}
        }
        i += 1;
    }
    out
}

/// CultureData.cs:2021-2055, 2061-2065 and 2077-2144 (GetTimeSeparator, GetSeparator, IndexOfTimePart,
/// UnescapeNlsString): the text after the first run of an hour, minute or second letter up to the next such letter
/// outside quotes, with quotes dropped and `\` escapes read; empty when there's none.
fn time_separator(format: &str) -> String {
    // A backslash keeps only a quote or a backslash from counting; a letter after it still counts.
    fn index_of_time_part(chars: &[char], start: usize) -> Option<usize> {
        let mut in_quote = false;
        let mut i = start;
        while i < chars.len() {
            match chars[i] {
                'H' | 'h' | 'm' | 's' if !in_quote => return Some(i),
                '\\' if matches!(chars.get(i + 1), Some('\'' | '\\')) => i += 1,
                '\'' => in_quote = !in_quote,
                _ => {}
            }
            i += 1;
        }
        None
    }
    let chars: Vec<char> = format.chars().collect();
    let Some(first) = index_of_time_part(&chars, 0) else {
        return String::new();
    };
    let mut start = first;
    run(&chars, &mut start, chars[first]);
    let Some(end) = index_of_time_part(&chars, start) else {
        return String::new();
    };
    let mut out = String::new();
    let mut i = start;
    while i < end {
        match chars[i] {
            '\'' => {}
            '\\' => {
                // .NET takes the escaped character even past the end of the separator.
                i += 1;
                if let Some(&c) = chars.get(i) {
                    out.push(c);
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// `GetLocaleInfoEx(LOCALE_NAME_USER_DEFAULT, LOCALE_SNAME)`, else the system's (CultureInfo.Windows.cs:44-50).
pub fn user_default_locale_name() -> Option<String> {
    nls_string(None, g::LOCALE_SNAME).or_else(|| {
        // SAFETY: LOCALE_NAME_SYSTEM_DEFAULT is a static null-terminated string.
        let name = unsafe { g::LOCALE_NAME_SYSTEM_DEFAULT.to_string() }.ok()?;
        nls_string(Some(&name), g::LOCALE_SNAME)
    })
}

/// `GetUserPreferredUILanguages(MUI_LANGUAGE_NAME)`: the whole list, nulls included, as .NET reads it.
pub fn preferred_ui_languages() -> Option<String> {
    let (mut count, mut length) = (0u32, 0u32);
    // SAFETY: the first call only asks for the length; the second gets a buffer of that length.
    unsafe {
        g::GetUserPreferredUILanguages(g::MUI_LANGUAGE_NAME, &mut count, None, &mut length).ok()?;
        let mut buffer = vec![0u16; length as usize];
        g::GetUserPreferredUILanguages(
            g::MUI_LANGUAGE_NAME,
            &mut count,
            Some(windows::core::PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
        .ok()?;
        Some(String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_take_dotnet_letters() {
        assert_eq!(to_dotnet_date_pattern("EEE, M/d/y"), "ddd, M/d/yyyy");
        assert_eq!(
            to_dotnet_date_pattern("cccc d 'de' LLLL 'de' y G"),
            "dddd d 'de' MMMM 'de' yyyy g"
        );
        assert_eq!(to_dotnet_date_pattern("d MMMMM yy"), "d MMM yy");
        assert_eq!(widen_two_digit_year("dd.MM.yy"), "dd.MM.yyyy");
        assert_eq!(widen_two_digit_year("'yy' d/M/yy"), "'yy' d/M/yyyy");
        assert_eq!(widen_two_digit_year("d/M/yyy"), "d/M/yyy");
        assert_eq!(to_dotnet_time_pattern("h:mm\u{202f}a"), "h:mm\u{202f}tt");
        assert_eq!(to_dotnet_time_pattern("K:mm a"), ":mm tt");
        assert_eq!(to_dotnet_time_pattern("HH 'h' mm"), "HH 'h' mm");
        assert_eq!(to_dotnet_time_pattern("B h:mm a"), "tt h:mm ");
        assert_eq!(
            to_dotnet_time_pattern("H:mm 'o''clock'"),
            "H:mm 'o\\'clock'"
        );
        assert_eq!(reescape("dd 'o''clock' \\"), "dd 'o\\'clock' \\\\");
    }

    #[test]
    fn time_separator_is_read_from_the_long_time_pattern() {
        assert_eq!(time_separator("HH:mm:ss"), ":");
        assert_eq!(time_separator("H.mm.ss"), ".");
        assert_eq!(time_separator("h:mm:ss tt"), ":");
        // Quotes are dropped and a backslash keeps the character after it.
        assert_eq!(time_separator("HH' h 'mm"), " h ");
        assert_eq!(time_separator("HH\\'mm"), "'");
        // A letter in quotes doesn't end the separator.
        assert_eq!(time_separator("HH 'h' mm"), " h ");
        assert_eq!(time_separator("HH'm'.mm"), "m.");
        // No second part, or none at all.
        assert_eq!(time_separator("HH"), "");
        assert_eq!(time_separator("HH uur"), "");
        assert_eq!(time_separator("tt"), "");
        assert_eq!(time_separator(""), "");
        // fr-CA's pattern has no separator to find, so .NET fixes it at ':'.
        assert_eq!(culture_dates("fr-CA", None).unwrap().time_separator, ":");
        assert_eq!(invariant().time_separator, ":");
    }

    #[test]
    fn uses_24_hour_reads_an_h_in_the_short_time_pattern() {
        let with = |pattern: &str| CultureDates {
            short_time_pattern: pattern.to_owned(),
            ..invariant()
        };
        assert!(with("HH:mm").uses_24_hour());
        assert!(with("H.mm").uses_24_hour());
        assert!(!with("h:mm tt").uses_24_hour());
        assert!(!with("").uses_24_hour());
    }

    #[test]
    fn week_start_counts_from_sunday() {
        let days = [
            Weekday::Sunday,
            Weekday::Monday,
            Weekday::Tuesday,
            Weekday::Wednesday,
            Weekday::Thursday,
            Weekday::Friday,
            Weekday::Saturday,
        ];
        for (number, day) in (0..).zip(days) {
            assert_eq!(weekday(number), Some(day));
        }
        assert_eq!(weekday(7), None);
        assert_eq!(weekday(-1), None);
        assert!(week_start().is_ok());
    }

    /// Each .NET calendar ID gives Core's calendar.
    #[test]
    fn calendars_map_to_core() {
        let names = |calendar| {
            date_names(&CultureDates {
                calendar,
                ..invariant()
            })
            .map(|n| n.calendar)
        };
        for id in [
            GREGORIAN,
            GREGORIAN_US,
            GREGORIAN_ME_FRENCH,
            GREGORIAN_ARABIC,
            GREGORIAN_XLIT_ENGLISH,
            GREGORIAN_XLIT_FRENCH,
        ] {
            assert_eq!(names(id), Ok(CalendarSystem::Gregorian), "{id}");
        }
        assert_eq!(names(THAI), Ok(CalendarSystem::ThaiBuddhist));
        assert_eq!(names(UMALQURA), Ok(CalendarSystem::UmAlQura));
        assert_eq!(names(PERSIAN), Ok(CalendarSystem::Persian));
        assert_eq!(names(TAIWAN), Ok(CalendarSystem::Taiwan));
        assert_eq!(names(KOREA), Ok(CalendarSystem::Korean));
        assert_eq!(names(HEBREW), Ok(CalendarSystem::Hebrew));
        assert_eq!(
            names(JAPAN),
            Ok(CalendarSystem::Japanese {
                era_starts: japanese_era_starts()
            })
        );
        assert_eq!(
            names(HIJRI),
            Ok(CalendarSystem::Hijri {
                adjustment: hijri_adjustment(add_hijri_date().as_deref())
            })
        );
        // .NET's lunisolar calendars (13 to 21) never reach here: `default_calendar` makes them Gregorian.
        assert_eq!(names(15), Err(NamesError::UnsupportedCalendar(15)));
        assert_eq!(
            NamesError::UnsupportedCalendar(15).to_string(),
            "no calendar for .NET calendar 15"
        );
    }

    /// Windows' ICU lists the eras .NET found on the recording PC (the core-calendars probe and this crate's sweep);
    /// .NET's own list is the fallback.
    #[test]
    fn japanese_eras_come_from_icu() {
        let date = jiff::civil::date;
        assert_eq!(
            icu_japanese_era_starts(),
            Some(vec![
                date(2019, 5, 1),
                date(1989, 1, 8),
                date(1926, 12, 25),
                date(1912, 7, 30),
                date(1868, 9, 8),
            ])
        );
        assert_eq!(japanese_era_start(-1), None);
        assert_eq!(japanese_era_starts(), icu_japanese_era_starts().unwrap());
    }

    #[test]
    fn add_hijri_date_is_read_as_dotnet_reads_it() {
        for (value, adjustment) in [
            (None, 0),
            (Some(""), 0),
            (Some("AddHijriDate"), -1),
            (Some("addhijridate"), -1),
            (Some("ADDHIJRIDATE+2"), 2),
            (Some("AddHıjriDate+1"), 0),
            (Some("AddHijriDate+1"), 1),
            (Some("AddHijriDate-2"), -2),
            (Some("AddHijriDate2"), 2),
            (Some("AddHijriDate -1 "), -1),
            (Some("AddHijriDate\t+01\r\n"), 1),
            (Some("AddHijriDate+1\0\0"), 1),
            (Some("AddHijriDate+1\0 "), 0),
            (Some("AddHijriDate-0"), 0),
            (Some("AddHijriDate+3"), 0),
            (Some("AddHijriDate-99999999999"), 0),
            (Some("AddHijriDate+ 1"), 0),
            (Some("AddHijriDate1.0"), 0),
            (Some("AddHijriDate١"), 0),
            (Some("AddHijriDat"), 0),
            (Some("+1"), 0),
            (Some("1"), 0),
            (Some(" AddHijriDate+1"), 0),
        ] {
            assert_eq!(hijri_adjustment(value), adjustment, "{value:?}");
        }
    }

    /// The registry reading on a made-up key of this test's own, removed afterwards. What .NET's `GetValue` gives for
    /// the same values was measured: text kept whole, an expandable one cut at its first null, then expanded.
    #[test]
    fn registry_text_reads_text_values_only() {
        use windows::Win32::System::Registry::{
            HKEY_CURRENT_USER, REG_DWORD, REG_EXPAND_SZ, REG_SZ, RegDeleteTreeW, RegSetKeyValueW,
        };
        let key = format!(r"Software\DayflowerTest-regional-{}", std::process::id());
        let set = |name: &str, kind: u32, data: &[u8]| {
            let (key, name) = (wide(&key), wide(name));
            // SAFETY: the names are null-terminated and `data` is as long as given.
            let status = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key.as_ptr()),
                    PCWSTR(name.as_ptr()),
                    kind,
                    Some(data.as_ptr().cast()),
                    u32::try_from(data.len()).unwrap(),
                )
            };
            assert!(status.is_ok(), "{status:?}");
        };
        let text = |s: &str| {
            wide(s)
                .iter()
                .flat_map(|u| u.to_le_bytes())
                .collect::<Vec<u8>>()
        };
        set("plain", REG_SZ.0, &text("AddHijriDate+1"));
        set(
            "expanded",
            REG_EXPAND_SZ.0,
            &text("AddHijriDate%SystemRoot%%DAYFLOWER_UNSET_VARIABLE%"),
        );
        set("number", REG_DWORD.0, &1u32.to_le_bytes());
        set("plain null", REG_SZ.0, &text("AddHijriDate+1\0junk"));
        set(
            "expanded null",
            REG_EXPAND_SZ.0,
            &text("AddHijriDate+1\0%SystemRoot%"),
        );
        let read = |name| registry_text(&key, name);
        let results = (
            read("plain"),
            read("expanded"),
            read("number"),
            read("missing"),
            read("plain null"),
            read("expanded null"),
        );
        // SAFETY: the key name is null-terminated; it is this test's own.
        let deleted = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(&key).as_ptr())) };
        assert!(deleted.is_ok(), "{deleted:?}");
        assert_eq!(results.0.as_deref(), Some("AddHijriDate+1"));
        // A set variable is expanded, and an unset one stays as written, as Windows' expansion leaves it.
        let system_root = std::env::var("SystemRoot").unwrap();
        assert_eq!(
            results.1,
            Some(format!(
                "AddHijriDate{system_root}%DAYFLOWER_UNSET_VARIABLE%"
            ))
        );
        assert_eq!(results.2, None);
        assert_eq!(results.3, None);
        assert_eq!(results.4.as_deref(), Some("AddHijriDate+1\0junk"));
        assert_eq!(results.5.as_deref(), Some("AddHijriDate+1"));
        assert_eq!(registry_text(&key, "plain"), None);
    }

    /// .NET's Hebrew month lists: the common year's with Adar 6th, the leap year's with Adar I 6th; Adar II 7th in
    /// both. Other calendars' leap-year names are the month names.
    #[test]
    fn hebrew_leap_year_names_differ_in_the_sixth_month_only() {
        let hebrew = culture_dates_in("he-IL", None, Some(HEBREW)).unwrap();
        let (common, leap) = (&hebrew.month_names, &hebrew.leap_year_month_names);
        assert_eq!(common.len(), 13);
        assert_ne!(common[5], leap[5]);
        assert_eq!(
            (0..13)
                .filter(|&i| i != 5)
                .map(|i| &common[i])
                .collect::<Vec<_>>(),
            (0..13)
                .filter(|&i| i != 5)
                .map(|i| &leap[i])
                .collect::<Vec<_>>()
        );
        let gregorian = culture_dates("he-IL", None).unwrap();
        assert_eq!(gregorian.leap_year_month_names, gregorian.month_names);
        assert_eq!(gregorian.month_names[12], "");
    }

    /// The names .NET gave, recorded in the repo's golden file. The cultures come from the file.
    #[test]
    fn names_match_the_golden_file() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/date-names.json"
        );
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = json["cases"].as_array().unwrap();
        assert!(cases.len() >= 8, "{}", cases.len());
        for case in cases {
            // "ja-JP" in its own calendar, or "ja-JP/JapaneseCalendar" in one set by hand.
            let key = case["culture"].as_str().unwrap();
            let (culture, set_by_hand) =
                key.split_once('/').map_or((key, false), |(c, _)| (c, true));
            let id = match case["calendar"].as_str().unwrap() {
                "GregorianCalendar" => GREGORIAN,
                "JapaneseCalendar" => JAPAN,
                "TaiwanCalendar" => TAIWAN,
                "KoreanCalendar" => KOREA,
                "HijriCalendar" => HIJRI,
                "ThaiBuddhistCalendar" => THAI,
                "HebrewCalendar" => HEBREW,
                "UmAlQuraCalendar" => UMALQURA,
                "PersianCalendar" => PERSIAN,
                other => panic!("{other}"),
            };
            let dates = culture_dates_in(culture, None, set_by_hand.then_some(id)).unwrap();
            assert_eq!(dates.calendar, id, "{key}");
            let names = date_names(&dates).unwrap();
            // The recorder set the Hijri adjustment by hand, and the eras of a variant in brackets ("(Reiwa only)"); the
            // names don't depend on either. Windows' eras are compared for the plain Japanese calendar.
            if let (CalendarSystem::Japanese { era_starts }, Some(recorded)) =
                (&names.calendar, case.get("era_starts"))
                && !key.contains('(')
            {
                let mut era_starts: Vec<String> =
                    era_starts.iter().map(ToString::to_string).collect();
                let mut recorded: Vec<String> = recorded
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect();
                era_starts.sort();
                recorded.sort();
                assert_eq!(era_starts, recorded, "{key}");
            }
            let list = |field: &str| -> Vec<String> {
                case[field]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect()
            };
            for (field, ours) in [
                ("day_names", names.day_names.to_vec()),
                (
                    "abbreviated_day_names",
                    names.abbreviated_day_names.to_vec(),
                ),
                ("month_names", names.month_names.to_vec()),
                ("month_genitive_names", names.month_genitive_names.to_vec()),
                (
                    "abbreviated_month_names",
                    names.abbreviated_month_names.to_vec(),
                ),
                (
                    "abbreviated_month_genitive_names",
                    names.abbreviated_month_genitive_names.to_vec(),
                ),
                (
                    "leap_year_month_names",
                    names.leap_year_month_names.to_vec(),
                ),
            ] {
                assert_eq!(ours, list(field), "{key} {field}");
            }
        }
    }

    /// The one calendar change the as-user sweep showed: neutral "ar" gets Umm al-Qura from NLS, which ICU doesn't
    /// list for it, so .NET's insert branch (not the swap) ran.
    #[test]
    fn neutral_arabic_takes_umm_al_qura_by_insert() {
        let locale = icu_locale("ar", false).unwrap();
        assert!(!icu_calendars(&locale).contains(&UMALQURA));
        assert_eq!(nls_int("ar", g::LOCALE_ICALENDARTYPE), UMALQURA);
        assert_eq!(culture_dates("ar", Some("ar")).unwrap().calendar, UMALQURA);
    }

    /// Windows' alternate sort names, such as "es-ES_tradnl".
    fn alternate_sorts() -> Vec<String> {
        unsafe extern "system" fn add(
            name: PCWSTR,
            _: u32,
            list: windows::Win32::Foundation::LPARAM,
        ) -> windows::core::BOOL {
            // SAFETY: Windows passes a null-terminated name, and `list` is the vector below, alive for the call.
            unsafe { (*(list.0 as *mut Vec<String>)).push(name.to_string().unwrap_or_default()) };
            true.into()
        }
        let mut list: Vec<String> = Vec::new();
        // SAFETY: `add` only runs during this call, while `list` is borrowed for it.
        unsafe {
            g::EnumSystemLocalesEx(
                Some(add),
                g::LOCALE_ALTERNATE_SORTS,
                windows::Win32::Foundation::LPARAM(&raw mut list as isize),
                None,
            )
        }
        .unwrap();
        list
    }

    /// Decided 2026-12-11: a regional format ICU spells differently from Windows takes the user's own settings, read
    /// under Windows' name. .NET applies none there (`overrides_applied` false) and uses the format's defaults.
    #[test]
    fn valencian_and_alternate_sorts_take_the_users_own_settings() {
        let sorts = alternate_sorts();
        assert!(sorts.iter().any(|name| name == "es-ES_tradnl"), "{sorts:?}");
        for name in std::iter::once("ca-ES-valencia".to_owned()).chain(sorts) {
            let dates = culture_dates(&name, Some(&name)).unwrap();
            let nls = |lctype| nls_string(Some(&name), lctype).unwrap();
            assert!(dates.overrides_applied, "{name}");
            assert_eq!(
                dates.short_time_pattern,
                nls(g::LOCALE_SSHORTTIME),
                "{name}"
            );
            assert_eq!(dates.am_designator, nls(g::LOCALE_S1159), "{name}");
            assert_eq!(dates.pm_designator, nls(g::LOCALE_S2359), "{name}");
            assert_eq!(
                dates.time_separator,
                time_separator(&reescape(&nls(g::LOCALE_STIMEFORMAT))),
                "{name}"
            );
            if nls_int(&name, g::LOCALE_ICALENDARTYPE) == dates.calendar {
                assert_eq!(
                    dates.short_date_pattern,
                    reescape(&nls(g::LOCALE_SSHORTDATE)),
                    "{name}"
                );
            }
        }
        // The rule doesn't reach a display language that only shares the language and region (decided: as .NET).
        assert!(
            !culture_dates("es-ES", Some("es-ES_tradnl"))
                .unwrap()
                .overrides_applied
        );
    }

    #[test]
    fn display_language_names_are_read() {
        assert!(display_language_date_names().is_ok());
    }
}
