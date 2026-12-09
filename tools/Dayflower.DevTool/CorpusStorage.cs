// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using System.Text.Json.Nodes;
using Dayflower.Core.Model;
using Dayflower.Core.Providers;
using Dayflower.Core.Storage;
using Dayflower.Storage;
using Microsoft.Data.Sqlite;

/// <summary>
/// The golden file for the cache (Dayflower.Storage.SqliteCalendarStore): each case runs operations, written as JSON,
/// on a new cache file, and records what each returned or threw, and after each change every row of every table with
/// its SQLite type, the schema, <c>user_version</c> and the journal mode. The Rust test runs the same operations on its
/// cache and must leave the same rows. At the end, each case reads the cache back as the app does; the Rust test
/// rebuilds the C# file from the last dump and must read the same (docs/RUST-PORT.md, section 2: a C#-written cache).
/// </summary>
/// <remarks>
/// Times are written as in the other golden files: "2026-11-06T09:00:00+01:00", or "2026-11-06" for a whole day.
/// Secrets are made-up bytes, as hex; the protector isn't involved.
/// </remarks>
internal static partial class Corpus
{
    private const string Mine = "google:1";

    private static void RecordStorage(string folder)
    {
        var cases = new List<JsonObject>();

        void Add(string name, params JsonObject[] ops) => cases.Add(StorageCase(name, ops));

        // SqliteCalendarStoreTests, one case each.
        Add("test: accounts keep the order they were added in",
            SaveAccount("google:b", "b@example.com", "01"),
            SaveAccount("google:a", "a@example.com", "02"),
            SaveAccount("google:b", "b-renamed@example.com", "03", "NeedsSignIn"),
            Query("accounts"), Query("account_secret", ("account", "google:b")));
        Add("test: account state and last sync are saved",
            SaveAccount(Mine, "me@example.com", "01"),
            Op("set_account_state", ("account", Mine), ("state", "NeedsSignIn")),
            Op("set_account_synced", ("account", Mine), ("at", "2026-11-06T00:00:00+00:00")),
            Query("accounts"));
        Add("test: calendars are saved with their details",
            [.. WithCalendars(Calendar("primary"), Calendar("holidays", visible: false, name: "Holidays")),
             Query("calendars", ("account", Mine)), Query("calendar_list_sync_token", ("account", Mine))]);
        Add("test: hiding a calendar survives later syncs",
            [.. WithCalendars(Calendar("primary")),
             Op("set_calendar_visible", ("account", Mine), ("calendar", "primary"), ("visible", false)),
             CalendarChanges(false, [Calendar("primary", name: "Renamed")], [], "list-2"),
             Query("calendars", ("account", Mine))]);
        Add("test: full calendar sync drops calendars no longer listed with their events",
            [.. WithCalendars(Calendar("primary"), Calendar("old")),
             EventChanges("old", true, [Timed("e1", "2026-11-06T00:00:00+00:00", "2026-11-06T01:00:00+00:00")], "t"),
             CalendarChanges(true, [Calendar("primary")], [], "list-2"),
             Query("calendars", ("account", Mine)), Query("stats")]);
        Add("test: event sync saves events and the token",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true,
                 [Timed("a", "2026-11-06T09:00:00+00:00", "2026-11-06T10:00:00+00:00"),
                  Timed("b", "2026-11-06T13:00:00+00:00", "2026-11-06T14:00:00+00:00")], "sync-1"),
             Query("event_sync_token", ("account", Mine), ("calendar", "primary")), Query("stats")]);
        Add("test: full event sync replaces everything and incremental sync patches",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("a", Nov6, Nov6Plus1h), Timed("b", Nov6, Nov6Plus1h)], "t1"),
             EventChanges("primary", false, [Removed("a"), Timed("c", Nov6, Nov6Plus1h)], "t2"),
             Events("2026-11-05T00:00:00+00:00", "2026-11-07T00:00:00+00:00"),
             EventChanges("primary", true, [Timed("d", Nov6, Nov6Plus1h)], "t3"),
             Events("2026-11-05T00:00:00+00:00", "2026-11-07T00:00:00+00:00")]);
        Add("test: local changes show at once and leave the sync token",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("a", Nov6, Nov6Plus1h), Timed("b", Nov6, Nov6Plus1h)], "t1"),
             LocalChanges("primary",
                 [Removed("a"), Timed("b", "2026-11-06T05:00:00+00:00", "2026-11-06T06:00:00+00:00"), Timed("new", Nov6, Nov6Plus1h)]),
             Events("2026-11-05T00:00:00+00:00", "2026-11-07T00:00:00+00:00"),
             Query("event_sync_token", ("account", Mine), ("calendar", "primary")),
             Query("event", ("account", Mine), ("calendar", "primary"), ("id", "new")),
             Query("event", ("account", Mine), ("calendar", "primary"), ("id", "a"))]);
        Add("test: removing a series removes its changed occurrences",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true,
                 [Timed("series", "2026-10-07T00:00:00+00:00", "2026-10-07T00:15:00+00:00", recurrence: ["RRULE:FREQ=DAILY"]),
                  Timed("series_1", "2026-11-06T11:00:00+00:00", "2026-11-06T11:15:00+00:00", "series", "2026-11-06T08:00:00+00:00")], "t1"),
             EventChanges("primary", false, [Removed("series")], "t2"),
             Query("stats")]);
        Add("test: range query finds overlapping events, series and moved occurrences",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true,
                 [Timed("inside", "2026-11-06T09:00:00+00:00", "2026-11-06T10:00:00+00:00"),
                  Timed("overnight", "2026-11-05T23:00:00+00:00", "2026-11-06T01:00:00+00:00"),
                  Timed("later", "2026-11-16T00:00:00+00:00", "2026-11-16T01:00:00+00:00"),
                  Timed("old-series", "2025-11-06T00:00:00+00:00", "2025-11-06T00:15:00+00:00", recurrence: ["RRULE:FREQ=WEEKLY"]),
                  Timed("future-series", "2026-12-06T00:00:00+00:00", "2026-12-06T00:15:00+00:00", recurrence: ["RRULE:FREQ=WEEKLY"]),
                  Timed("moved-away", "2026-11-26T00:00:00+00:00", "2026-11-26T00:15:00+00:00", "old-series", "2026-11-06T09:00:00+00:00"),
                  Change("all-day", Event("2026-11-06", "2026-11-07", zone: null, uid: null), "{}")], "t1"),
             Events("2026-11-06T00:00:00+00:00", "2026-11-07T00:00:00+00:00")]);
        Add("test: changed occurrences of a series can be listed",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true,
                 [Timed("series", Nov6, "2026-11-06T00:15:00+00:00", recurrence: ["RRULE:FREQ=DAILY"]),
                  Timed("series_1", "2026-11-07T00:00:00+00:00", "2026-11-07T00:15:00+00:00", "series", "2026-11-07T00:00:00+00:00"),
                  Timed("series_2", "2026-11-08T00:00:00+00:00", "2026-11-08T00:15:00+00:00", "series", "2026-11-08T00:00:00+00:00"),
                  Timed("other", Nov6, "2026-11-06T00:15:00+00:00")], "t1"),
             Query("overrides", ("account", Mine), ("calendar", "primary"), ("series", "series"))]);
        Add("test: removing an account removes its calendars and events",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("a", Nov6, Nov6Plus1h)], "t"),
             Op("remove_account", ("account", Mine)),
             Query("stats")]);
        Add("test: reopening keeps the data",
            [.. WithCalendars(Calendar("primary")), Op("reopen"), Query("calendars")]);

        // Times as the columns hold them.
        Add("time: a sync time with an offset and a fraction of a second",
            SaveAccount(Mine, "me@example.com", "01"),
            Op("set_account_synced", ("account", Mine), ("at", "2026-11-06T09:30:00.1234567+02:00")),
            Query("accounts"));
        Add("time: a timed event before 1970 with a fraction of a second",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("old", "1969-12-31T23:59:59.5+00:00", "1970-01-01T00:00:00.5+00:00")], "t1"),
             Events("1969-12-31T23:59:59.5+00:00", "1970-01-01T00:00:00.25+00:00")]);
        Add("time: whole days widen by 14 hours, and a series has no end",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true,
                 [Change("day", Event("2026-11-06", "2026-11-07", zone: null), "{\"id\":\"day\"}"),
                  Change("days", Event("2026-11-06", "2026-11-09", zone: null, recurrence: ["RRULE:FREQ=MONTHLY"]), "{\"id\":\"days\"}"),
                  Change("days_1", Event("2026-12-07", "2026-12-08", zone: null, seriesId: "days", originalStart: "2026-12-06"), "{\"id\":\"days_1\"}"),
                  Timed("zoned", "2026-11-06T09:00:00-05:00", "2026-11-06T10:30:00-05:00", zone: "America/New_York")], "t1"),
             Events("2026-11-05T09:00:00+00:00", "2026-11-05T10:00:01+00:00")]);
        Add("time: a whole day at the end of 9999",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Change("last", Event("9999-12-31", "9999-12-31", zone: null), "{}")], "t1"),
             Events("9999-12-30T00:00:00+00:00", "9999-12-30T12:00:00+00:00")]);
        // C# can't write 14 hours before 1 January of the year 1 (EventTime.EarliestUtc throws), so the save fails.
        Add("time: a whole day on 1 January of the year 1",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Change("first", Event("0001-01-01", "0001-01-02", zone: null), "{}")], "t1")]);
        Add("twin: a whole day on 1 January of the year 401",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Change("first", Event("0401-01-01", "0401-01-02", zone: null), "{}")], "t1")]);

        // The range query's edges: an end on its start counts, a start on its end doesn't, and moved occurrences
        // count from 28 hours before to 28 hours after.
        Add("query: the edges of the range",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true,
                 [Timed("ends-at-from", "2026-11-05T23:00:00+00:00", "2026-11-06T00:00:00+00:00"),
                  Timed("ends-before-from", "2026-11-05T22:00:00+00:00", "2026-11-05T23:59:59+00:00"),
                  Timed("starts-at-to", "2026-11-07T00:00:00+00:00", "2026-11-07T01:00:00+00:00"),
                  Timed("series-at-to", "2026-11-07T00:00:00+00:00", "2026-11-07T00:15:00+00:00", recurrence: ["RRULE:FREQ=DAILY"]),
                  Timed("moved-from-wide-start", "2026-12-01T00:00:00+00:00", "2026-12-01T01:00:00+00:00", "x", "2026-11-04T20:00:00+00:00"),
                  Timed("moved-from-before", "2026-12-01T00:00:00+00:00", "2026-12-01T01:00:00+00:00", "x", "2026-11-04T19:59:59+00:00"),
                  Timed("moved-from-wide-end", "2026-12-01T00:00:00+00:00", "2026-12-01T01:00:00+00:00", "x", "2026-11-08T04:00:00+00:00"),
                  Timed("moved-from-just-inside", "2026-12-01T00:00:00+00:00", "2026-12-01T01:00:00+00:00", "x", "2026-11-08T03:59:59+00:00")], "t1"),
             Events("2026-11-06T00:00:00+00:00", "2026-11-07T00:00:00+00:00"),
             Events("2026-11-06T00:00:00.5+00:00", "2026-11-06T23:59:59.5+00:00")]);

        Add("query: the last range end C# can move 28 hours on",
            [.. WithCalendars(Calendar("primary")), Events("9999-12-30T19:00:00+00:00", "9999-12-30T19:59:59.9999999+00:00")]);
        Add("query: a range end just past it",
            [.. WithCalendars(Calendar("primary")), Events("9999-12-30T19:00:00+00:00", "9999-12-30T20:00:00+00:00")]);
        Add("query: a range ending within 28 hours of the end of 9999",
            [.. WithCalendars(Calendar("primary")), Events("9999-12-30T20:00:00+00:00", "9999-12-30T21:00:00+00:00")]);

        // At the ends of the years: C# moves the window 28 hours on its own clock and throws where that leaves its dates.
        // The year-1 rule (2026-12-08) and the decision of 2026-12-09 give the Rust cache's answer; each has a twin.
        Add("query: a range starting at the year 1",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("early", "0001-01-01T12:00:00+00:00", "0001-01-01T13:00:00+00:00")], "t1"),
             Events("0001-01-01T00:00:00+00:00", "0001-01-02T00:00:00+00:00")]);
        Add("twin: a range starting at the year 401",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("early", "0401-01-01T12:00:00+00:00", "0401-01-01T13:00:00+00:00")], "t1"),
             Events("0401-01-01T00:00:00+00:00", "0401-01-02T00:00:00+00:00")]);
        Add("query: a range in the last hours of 9999, asked ahead of UTC",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("late", "9999-12-30T06:10:00+00:00", "9999-12-30T06:20:00+00:00")], "t1"),
             Events("9999-12-30T20:00:00+14:00", "9999-12-30T20:30:00+14:00")]);
        Add("twin: the same range asked in UTC",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("late", "9999-12-30T06:10:00+00:00", "9999-12-30T06:20:00+00:00")], "t1"),
             Events("9999-12-30T06:00:00+00:00", "9999-12-30T06:30:00+00:00")]);

        // Calendars.
        Add("calendars: every account's, in account order, primary first, then by name ignoring case",
            SaveAccount("google:b", "b@example.com", "01"),
            SaveAccount("google:a", "a@example.com", "02"),
            CalendarChanges(true, [Calendar("zeta", name: "zeta", account: "google:a"), Calendar("primary", name: "Zz", account: "google:a")],
                [], "list-a", account: "google:a"),
            CalendarChanges(true,
                [Calendar("c1", name: "banana", account: "google:b"), Calendar("c2", name: "Apple", account: "google:b"),
                 Calendar("c3", name: "apple", account: "google:b"), Calendar("c4", name: "Ćma", account: "google:b"),
                 Calendar("c5", name: "cma", account: "google:b")],
                [], "list-b", account: "google:b"),
            Query("calendars"), Query("calendars", ("account", "google:a")));
        Add("calendars: details left out, and several reminders",
            [.. WithCalendars(
                 Calendar("bare", name: "Bare", timeZone: null, background: null, foreground: null, reminders: [], access: "FreeBusyReader"),
                 Calendar("many", name: "Many", access: "Writer", reminders: [("Email", 1440), ("Popup", 0), ("Popup", 30)])),
             Query("calendars", ("account", Mine))]);
        Add("calendars: removed in an incremental sync, with their events",
            [.. WithCalendars(Calendar("primary"), Calendar("gone")),
             EventChanges("gone", true, [Timed("e", Nov6, Nov6Plus1h)], "t"),
             CalendarChanges(false, [], ["gone"], "list-2"),
             Query("calendars", ("account", Mine)), Query("stats")]);
        Add("calendars: an update keeps the calendar's events and sync token",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true, [Timed("e", Nov6, Nov6Plus1h)], "t1"),
             CalendarChanges(true, [Calendar("primary", name: "Changed", access: "Reader")], [], "list-2"),
             Query("event_sync_token", ("account", Mine), ("calendar", "primary")), Query("stats")]);
        Add("calendars: a list with no next token",
            [.. WithCalendars(Calendar("primary")),
             CalendarChanges(false, [Calendar("primary")], [], null),
             Query("calendar_list_sync_token", ("account", Mine))]);

        // Accounts.
        Add("accounts: saving again keeps the provider and the place",
            SaveAccount("google:a", "a@example.com", "01"),
            SaveAccount("google:b", "b@example.com", "02", displayName: "Bee"),
            SaveAccount("google:a", "a2@example.com", "0a0b", provider: "other", displayName: "Ay"),
            Query("accounts"), Query("account_secret", ("account", "google:a")), Query("account_secret", ("account", "google:none")));

        // Events.
        Add("events: saved to a calendar that isn't there",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("missing", true, [Timed("e", Nov6, Nov6Plus1h)], "t1"),
             Query("stats")]);
        Add("events: removing one that isn't there, and an incremental sync with no next token",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", false, [Removed("nothing")], null),
             Query("event_sync_token", ("account", Mine), ("calendar", "primary")), Query("stats")]);
        Add("events: statuses, and no UID",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true,
                 [Change("tentative", Event(Nov6, Nov6Plus1h, status: "Tentative"), "{}"),
                  Change("cancelled", Event(Nov6, Nov6Plus1h, status: "Cancelled", uid: null), "{}")], "t1")]);
        Add("events: a changed occurrence removed on its own, and its series' overrides",
            [.. WithCalendars(Calendar("primary")),
             EventChanges("primary", true,
                 [Timed("s", Nov6, "2026-11-06T00:30:00+00:00", recurrence: ["RRULE:FREQ=DAILY"]),
                  Timed("s_1", "2026-11-07T09:00:00+00:00", "2026-11-07T09:30:00+00:00", "s", "2026-11-07T00:00:00+00:00"),
                  Timed("s_2", "2026-11-08T09:00:00+00:00", "2026-11-08T09:30:00+00:00", "s", "2026-11-08T00:00:00+00:00")], "t1"),
             LocalChanges("primary", [Removed("s_1")]),
             Query("overrides", ("account", Mine), ("calendar", "primary"), ("series", "s")),
             Query("stats")]);

        // Each statement keeps to its own account and calendar.
        Add("accounts: two accounts with the same calendar and event IDs",
            SaveAccount(Mine, "me@example.com", "01"),
            SaveAccount("google:2", "you@example.com", "02"),
            CalendarChanges(true, [Calendar("primary")], [], "l1"),
            CalendarChanges(true, [Calendar("primary", account: "google:2")], [], "m1", account: "google:2"),
            EventChanges("primary", true, SeriesWithOverride(), "t1"),
            EventChanges("primary", true, SeriesWithOverride(), "u1", account: "google:2"),
            Query("event", ("account", Mine), ("calendar", "primary"), ("id", "e")),
            Query("overrides", ("account", Mine), ("calendar", "primary"), ("series", "s")),
            Op("set_calendar_visible", ("account", "google:2"), ("calendar", "primary"), ("visible", false)),
            Query("calendars"),
            EventChanges("primary", false, [Removed("s")], "u2", account: "google:2"),
            Query("overrides", ("account", Mine), ("calendar", "primary"), ("series", "s")),
            Query("event_sync_token", ("account", Mine), ("calendar", "primary")),
            Query("event_sync_token", ("account", "google:2"), ("calendar", "primary")),
            EventChanges("primary", true, [Timed("f", Nov6, Nov6Plus1h)], "u3", account: "google:2"),
            Query("event", ("account", Mine), ("calendar", "primary"), ("id", "e")),
            Query("event", ("account", "google:2"), ("calendar", "primary"), ("id", "e")),
            Query("stats"));
        Add("events: looking up and hiding keep to their calendar",
            [.. WithCalendars(Calendar("primary"), Calendar("team")),
             EventChanges("primary", true, [Timed("e", Nov6, Nov6Plus1h)], "t1"),
             Query("event", ("account", Mine), ("calendar", "team"), ("id", "e")),
             Op("set_calendar_visible", ("account", Mine), ("calendar", "team"), ("visible", false)),
             Query("calendars", ("account", Mine))]);
        Add("accounts: removing, marking and syncing one of two",
            SaveAccount(Mine, "me@example.com", "01"),
            SaveAccount("google:2", "you@example.com", "02"),
            CalendarChanges(true, [Calendar("primary"), Calendar("shared")], [], "l1"),
            CalendarChanges(true, [Calendar("primary", account: "google:2"), Calendar("shared", account: "google:2")], [], "m1",
                account: "google:2"),
            EventChanges("shared", true, [Timed("e", Nov6, Nov6Plus1h)], "t1"),
            EventChanges("shared", true, [Timed("e", Nov6, Nov6Plus1h)], "u1", account: "google:2"),
            EventChanges("primary", true, [Timed("f", Nov6, Nov6Plus1h)], "u2", account: "google:2"),
            CalendarChanges(false, [], ["shared"], "m2", account: "google:2"),
            Op("set_account_state", ("account", "google:2"), ("state", "NeedsSignIn")),
            Op("set_account_synced", ("account", "google:2"), ("at", "2026-11-06T09:00:00+00:00")),
            Query("accounts"), Query("calendars"), Query("stats"),
            Op("remove_account", ("account", "google:2")),
            Query("accounts"), Query("calendars"), Query("stats"));
        Add("events: a removed series only takes changed occurrences in its own calendar",
            [.. WithCalendars(Calendar("primary"), Calendar("team")),
             EventChanges("primary", true, SeriesWithOverride(), "t1"),
             EventChanges("team", true, SeriesWithOverride(), "t1"),
             Query("overrides", ("account", Mine), ("calendar", "primary"), ("series", "s")),
             EventChanges("primary", false, [Removed("s")], "t2"),
             Query("overrides", ("account", Mine), ("calendar", "team"), ("series", "s")),
             Query("stats")]);

        // Files Dayflower didn't write this way.
        Add("cache: an account state it doesn't know",
            SaveAccount(Mine, "me@example.com", "01"), Sql("UPDATE accounts SET state = 7"), Query("accounts"));
        Add("cache: a calendar access it doesn't know",
            [.. WithCalendars(Calendar("primary")), Sql("UPDATE calendars SET access = 9"), Query("calendars")]);
        Add("cache: a reminder method it doesn't know",
            [.. WithCalendars(Calendar("primary")),
             Sql("UPDATE calendars SET default_reminders = '[{\"Method\":2,\"MinutesBefore\":5}]'"), Query("calendars")]);
        // System.Text.Json matches names exactly, ignores others, and gives a missing number its default.
        Add("cache: reminders written without some fields",
            [.. WithCalendars(Calendar("primary"), Calendar("team"), Calendar("zeta")),
             Sql("UPDATE calendars SET default_reminders = '[{\"MinutesBefore\":5}]' WHERE id = 'primary'"),
             Sql("UPDATE calendars SET default_reminders = '[{\"method\":1,\"minutesBefore\":5,\"Extra\":2}]' WHERE id = 'team'"),
             Sql("UPDATE calendars SET default_reminders = '[{}]' WHERE id = 'zeta'"),
             Query("calendars")]);
        Add("cache: an empty entry in the reminders",
            [.. WithCalendars(Calendar("primary")), Sql("UPDATE calendars SET default_reminders = '[null]'"), Query("calendars")]);
        Add("cache: a later version's cache is opened as it is",
            [.. WithCalendars(Calendar("primary")), Sql("PRAGMA user_version = 2"), Op("reopen"), Query("calendars")]);

        Write(folder, "storage", cases);
    }

    /// <summary>An event, a daily series and one changed occurrence of it.</summary>
    private static JsonObject[] SeriesWithOverride() =>
    [
        Timed("e", Nov6, Nov6Plus1h),
        Timed("s", Nov6, "2026-11-06T00:30:00+00:00", recurrence: ["RRULE:FREQ=DAILY"]),
        Timed("s_1", "2026-11-07T09:00:00+00:00", "2026-11-07T09:30:00+00:00", "s", "2026-11-07T00:00:00+00:00"),
    ];

    private const string Nov6 = "2026-11-06T00:00:00+00:00";
    private const string Nov6Plus1h = "2026-11-06T01:00:00+00:00";

    private static JsonObject Op(string op, params (string Name, JsonNode? Value)[] fields)
    {
        var json = new JsonObject { ["op"] = op };
        foreach (var (name, value) in fields)
        {
            json[name] = value;
        }

        return json;
    }

    private static JsonObject Query(string query, params (string Name, JsonNode? Value)[] fields) => Op(query, fields);

    private static JsonObject Sql(string sql) => Op("sql", ("sql", sql));

    private static JsonObject SaveAccount(string id, string email, string secretHex, string state = "Ok",
                                          string provider = "google", string? displayName = null) =>
        Op("save_account", ("account", new JsonObject
        {
            ["id"] = id,
            ["provider_id"] = provider,
            ["email"] = email,
            ["display_name"] = displayName,
            ["state"] = state,
        }), ("secret", secretHex));

    private static JsonObject[] WithCalendars(params JsonObject[] calendars) =>
        [SaveAccount(Mine, "me@example.com", "010203"), CalendarChanges(true, calendars, [], "list-1")];

    private static JsonObject Calendar(string id, bool visible = true, string name = "Work", string account = Mine,
                                       string? timeZone = "Europe/Warsaw", string? background = "#039be5",
                                       string? foreground = "#ffffff", string access = "Owner",
                                       (string Method, int Minutes)[]? reminders = null) =>
        new()
        {
            ["account_id"] = account,
            ["id"] = id,
            ["name"] = name,
            ["time_zone"] = timeZone,
            ["background_color"] = background,
            ["foreground_color"] = foreground,
            ["access"] = access,
            ["is_primary"] = id == "primary",
            ["is_visible"] = visible,
            ["default_reminders"] = new JsonArray((reminders ?? [("Popup", 10)])
                .Select(r => (JsonNode)new JsonObject { ["method"] = r.Method, ["minutes_before"] = r.Minutes }).ToArray()),
        };

    private static JsonObject CalendarChanges(bool full, JsonObject[] changed, string[] removed, string? next, string account = Mine) =>
        Op("apply_calendar_changes", ("account", account), ("full", full),
           ("changed", new JsonArray(changed.Select(c => (JsonNode)c).ToArray())),
           ("removed", new JsonArray(removed.Select(r => (JsonNode)r).ToArray())), ("next", next));

    private static JsonObject EventChanges(string calendar, bool full, JsonObject[] changes, string? next, string account = Mine) =>
        Op("apply_event_changes", ("account", account), ("calendar", calendar), ("full", full),
           ("changes", new JsonArray(changes.Select(c => (JsonNode)c).ToArray())), ("next", next));

    private static JsonObject LocalChanges(string calendar, JsonObject[] changes) =>
        Op("apply_local_changes", ("account", Mine), ("calendar", calendar),
           ("changes", new JsonArray(changes.Select(c => (JsonNode)c).ToArray())));

    private static JsonObject Events(string from, string to) => Op("events", ("from", from), ("to", to));

    private static JsonObject Removed(string id) => new() { ["id"] = id, ["event"] = null, ["payload"] = null };

    private static JsonObject Change(string id, JsonObject evt, string payload) =>
        new() { ["id"] = id, ["event"] = evt, ["payload"] = payload };

    private static JsonObject Timed(string id, string start, string end, string? seriesId = null, string? originalStart = null,
                                    string[]? recurrence = null, string? zone = "Europe/Warsaw") =>
        Change(id, Event(start, end, zone, seriesId: seriesId, originalStart: originalStart, recurrence: recurrence,
                         uid: id + "@google.com"), $$"""{"id":"{{id}}"}""");

    private static JsonObject Event(string start, string end, string? zone = "Europe/Warsaw", string status = "Confirmed",
                                    string? uid = "event@google.com", string? seriesId = null, string? originalStart = null,
                                    string[]? recurrence = null) =>
        new()
        {
            ["start"] = start,
            ["end"] = end,
            ["zone"] = zone,
            ["status"] = status,
            ["uid"] = uid,
            ["series_id"] = seriesId,
            ["original_start"] = originalStart,
            ["recurrence"] = new JsonArray((recurrence ?? []).Select(r => (JsonNode)r).ToArray()),
        };

    /// <summary>Runs a case's operations on a new cache file and records them, then removes the file.</summary>
    private static JsonObject StorageCase(string name, JsonObject[] ops)
    {
        string path = Path.Combine(Path.GetTempPath(), $"dayflower-corpus-{Guid.NewGuid():N}.db");
        try
        {
            var store = SqliteCalendarStore.Open(path);
            var steps = new JsonArray();
            foreach (var op in ops)
            {
                var step = new JsonObject { ["op"] = op.DeepClone() };
                string kind = op["op"]!.GetValue<string>();
                try
                {
                    if (kind == "reopen")
                    {
                        store = SqliteCalendarStore.Open(path);
                    }
                    else
                    {
                        step["result"] = RunStorageOp(store, path, op);
                    }
                }
                catch (Exception ex)
                {
                    step["throws"] = ex.GetType().Name;
                    step["message"] = ex.Message;
                }

                if (!IsStorageQuery(kind))
                {
                    step["dump"] = DumpCache(path);
                }

                steps.Add(step);
            }

            return new JsonObject { ["name"] = name, ["steps"] = steps, ["reads"] = ReadBack(store) };
        }
        finally
        {
            SqliteConnection.ClearAllPools();
            foreach (var file in new[] { path, path + "-wal", path + "-shm" })
            {
                File.Delete(file);
            }
        }
    }

    private static bool IsStorageQuery(string kind) =>
        kind is "accounts" or "account_secret" or "calendars" or "calendar_list_sync_token" or "event_sync_token"
            or "events" or "event" or "overrides" or "stats";

    private static JsonNode? RunStorageOp(SqliteCalendarStore store, string path, JsonObject op)
    {
        string S(string field) => op[field]!.GetValue<string>();
        string? N(string field) => op[field]?.GetValue<string>();
        T Wait<T>(Task<T> task) => task.GetAwaiter().GetResult();
        void Done(Task task) => task.GetAwaiter().GetResult();

        switch (S("op"))
        {
            case "save_account":
                var a = op["account"]!;
                Done(store.SaveAccountAsync(
                    new AccountRecord(a["id"]!.GetValue<string>(), a["provider_id"]!.GetValue<string>(), a["email"]!.GetValue<string>(),
                                      a["display_name"]?.GetValue<string>(), 0, Enum.Parse<AccountState>(a["state"]!.GetValue<string>()), null),
                    Convert.FromHexString(S("secret"))));
                return null;
            case "set_account_state":
                Done(store.SetAccountStateAsync(S("account"), Enum.Parse<AccountState>(S("state"))));
                return null;
            case "set_account_synced":
                Done(store.SetAccountSyncedAsync(S("account"), DateTimeOffset.Parse(S("at"), CultureInfo.InvariantCulture)));
                return null;
            case "remove_account":
                Done(store.RemoveAccountAsync(S("account")));
                return null;
            case "apply_calendar_changes":
                Done(store.ApplyCalendarChangesAsync(S("account"), new CalendarListChanges(
                    op["full"]!.GetValue<bool>(),
                    op["changed"]!.AsArray().Select(c => ToCalendar(c!)).ToList(),
                    op["removed"]!.AsArray().Select(r => r!.GetValue<string>()).ToList(),
                    N("next"))));
                return null;
            case "set_calendar_visible":
                Done(store.SetCalendarVisibleAsync(S("account"), S("calendar"), op["visible"]!.GetValue<bool>()));
                return null;
            case "apply_event_changes":
                Done(store.ApplyEventChangesAsync(S("account"), S("calendar"), new EventChangeSet(
                    op["full"]!.GetValue<bool>(), ToChanges(S("account"), S("calendar"), op["changes"]!), N("next"))));
                return null;
            case "apply_local_changes":
                Done(store.ApplyLocalChangesAsync(S("account"), S("calendar"), ToChanges(S("account"), S("calendar"), op["changes"]!)));
                return null;
            case "sql":
                using (var db = new SqliteConnection(new SqliteConnectionStringBuilder { DataSource = path }.ToString()))
                {
                    db.Open();
                    using var cmd = db.CreateCommand();
                    cmd.CommandText = S("sql");
                    cmd.ExecuteNonQuery();
                }

                return null;
            case "accounts":
                return new JsonArray(Wait(store.GetAccountsAsync()).Select(a => (JsonNode)ShowAccount(a)).ToArray());
            case "account_secret":
                return Wait(store.GetAccountSecretAsync(S("account"))) is { } secret ? Convert.ToHexString(secret).ToLowerInvariant() : null;
            case "calendars":
                return new JsonArray(Wait(store.GetCalendarsAsync(N("account"))).Select(c => (JsonNode)ShowCalendar(c)).ToArray());
            case "calendar_list_sync_token":
                return Wait(store.GetCalendarListSyncTokenAsync(S("account")));
            case "event_sync_token":
                return Wait(store.GetEventSyncTokenAsync(S("account"), S("calendar")));
            case "events":
                return ShowStored(Wait(store.GetEventsAsync(
                    DateTimeOffset.Parse(S("from"), CultureInfo.InvariantCulture), DateTimeOffset.Parse(S("to"), CultureInfo.InvariantCulture))));
            case "event":
                return Wait(store.GetEventAsync(new EventKey(S("account"), S("calendar"), S("id")))) is { } stored
                    ? ShowStored([stored])[0]!.DeepClone()
                    : null;
            case "overrides":
                return ShowStored(Wait(store.GetOccurrenceOverridesAsync(new EventKey(S("account"), S("calendar"), S("series")))));
            case "stats":
                var stats = Wait(store.GetStatsAsync());
                return new JsonObject
                {
                    ["accounts"] = stats.Accounts,
                    ["calendars"] = stats.Calendars,
                    ["events"] = stats.Events,
                    ["series"] = stats.Series,
                    ["occurrence_overrides"] = stats.OccurrenceOverrides,
                };
            default:
                throw new ArgumentException("Unknown storage operation " + S("op"));
        }
    }

    private static CalendarRecord ToCalendar(JsonNode c) => new(
        c["account_id"]!.GetValue<string>(), c["id"]!.GetValue<string>(), c["name"]!.GetValue<string>(),
        c["time_zone"]?.GetValue<string>(), c["background_color"]?.GetValue<string>(), c["foreground_color"]?.GetValue<string>(),
        Enum.Parse<CalendarAccess>(c["access"]!.GetValue<string>()), c["is_primary"]!.GetValue<bool>(), c["is_visible"]!.GetValue<bool>(),
        c["default_reminders"]!.AsArray()
            .Select(r => new Reminder(Enum.Parse<ReminderMethod>(r!["method"]!.GetValue<string>()), r["minutes_before"]!.GetValue<int>()))
            .ToList());

    private static List<EventChange> ToChanges(string account, string calendar, JsonNode changes) =>
        changes.AsArray().Select(c =>
        {
            string id = c!["id"]!.GetValue<string>();
            if (c["event"] is not JsonObject e)
            {
                return new EventChange(id, null, c["payload"]?.GetValue<string>());
            }

            string? zone = e["zone"]?.GetValue<string>();
            EventTime Time(string text) => text.Length == 10
                ? EventTime.AllDay(DateOnly.ParseExact(text, "yyyy-MM-dd", CultureInfo.InvariantCulture))
                : EventTime.At(DateTimeOffset.Parse(text, CultureInfo.InvariantCulture), zone);
            var evt = new CalendarEvent
            {
                Key = new EventKey(account, calendar, id),
                ICalUid = e["uid"]?.GetValue<string>(),
                Status = Enum.Parse<EventStatus>(e["status"]!.GetValue<string>()),
                Start = Time(e["start"]!.GetValue<string>()),
                End = Time(e["end"]!.GetValue<string>()),
                Recurrence = e["recurrence"]!.AsArray().Select(r => r!.GetValue<string>()).ToList(),
                RecurringEventId = e["series_id"]?.GetValue<string>(),
                OriginalStart = e["original_start"]?.GetValue<string>() is { } original
                    ? (original.Length == 10
                        ? EventTime.AllDay(DateOnly.ParseExact(original, "yyyy-MM-dd", CultureInfo.InvariantCulture))
                        : EventTime.At(DateTimeOffset.Parse(original, CultureInfo.InvariantCulture)))
                    : null,
            };
            return new EventChange(id, evt, c["payload"]?.GetValue<string>());
        }).ToList();

    private static JsonObject ShowAccount(AccountRecord a) => new()
    {
        ["id"] = a.Id,
        ["provider_id"] = a.ProviderId,
        ["email"] = a.Email,
        ["display_name"] = a.DisplayName,
        ["sort_order"] = a.SortOrder,
        ["state"] = a.State.ToString(),
        ["last_synced_utc"] = a.LastSyncedUtc?.UtcDateTime.ToString("yyyy-MM-dd'T'HH:mm:ss.fffffff'Z'", CultureInfo.InvariantCulture),
    };

    private static JsonObject ShowCalendar(CalendarRecord c) => new()
    {
        ["account_id"] = c.AccountId,
        ["id"] = c.Id,
        ["name"] = c.Name,
        ["time_zone"] = c.TimeZone,
        ["background_color"] = c.BackgroundColor,
        ["foreground_color"] = c.ForegroundColor,
        ["access"] = c.Access.ToString(),
        ["is_primary"] = c.IsPrimary,
        ["is_visible"] = c.IsVisible,
        ["default_reminders"] = new JsonArray(c.DefaultReminders
            .Select(r => r is null
                ? null
                : (JsonNode)new JsonObject { ["method"] = r.Method.ToString(), ["minutes_before"] = r.MinutesBefore }).ToArray()),
    };

    private static JsonArray ShowStored(IEnumerable<StoredEvent> stored) => new(stored.Select(s => (JsonNode)new JsonObject
    {
        ["account_id"] = s.Key.AccountId,
        ["calendar_id"] = s.Key.CalendarId,
        ["id"] = s.Key.EventId,
        ["provider"] = s.ProviderId,
        ["payload"] = s.Payload,
    }).ToArray());

    /// <summary>What the app reads from a cache: every account, calendar and sync token, the events, and the counts.</summary>
    private static JsonObject ReadBack(SqliteCalendarStore store)
    {
        var reads = new JsonObject();
        try
        {
            var accounts = store.GetAccountsAsync().GetAwaiter().GetResult();
            reads["accounts"] = new JsonArray(accounts.Select(a => (JsonNode)ShowAccount(a)).ToArray());
            reads["secrets"] = new JsonArray(accounts.Select(a => (JsonNode?)Convert.ToHexString(
                store.GetAccountSecretAsync(a.Id).GetAwaiter().GetResult() ?? []).ToLowerInvariant()).ToArray());
            reads["list_tokens"] = new JsonArray(accounts.Select(a =>
                (JsonNode?)store.GetCalendarListSyncTokenAsync(a.Id).GetAwaiter().GetResult()).ToArray());
            var calendars = store.GetCalendarsAsync().GetAwaiter().GetResult();
            reads["calendars"] = new JsonArray(calendars.Select(c => (JsonNode)ShowCalendar(c)).ToArray());
            reads["event_tokens"] = new JsonArray(calendars.Select(c =>
                (JsonNode?)store.GetEventSyncTokenAsync(c.AccountId, c.Id).GetAwaiter().GetResult()).ToArray());
            reads["events"] = ShowStored(store.GetEventsAsync(
                new DateTimeOffset(1900, 1, 1, 0, 0, 0, TimeSpan.Zero), new DateTimeOffset(2200, 1, 1, 0, 0, 0, TimeSpan.Zero))
                .GetAwaiter().GetResult());
            var stats = store.GetStatsAsync().GetAwaiter().GetResult();
            reads["stats"] = new JsonArray(stats.Accounts, stats.Calendars, stats.Events, stats.Series, stats.OccurrenceOverrides);
        }
        catch (Exception ex)
        {
            reads["throws"] = ex.GetType().Name;
            reads["message"] = ex.Message;
        }

        return reads;
    }

    /// <summary>
    /// Every row of every table, in primary-key order, each value as [its SQLite type, the value] (a blob as hex),
    /// starting with the row's <c>rowid</c>, which decides the order of a query without ORDER BY; the schema;
    /// <c>user_version</c>; and the journal mode.
    /// </summary>
    private static JsonObject DumpCache(string path)
    {
        using var db = new SqliteConnection(new SqliteConnectionStringBuilder { DataSource = path, Pooling = false }.ToString());
        db.Open();
        JsonNode? Scalar(string sql)
        {
            using var cmd = db.CreateCommand();
            cmd.CommandText = sql;
            return cmd.ExecuteScalar() switch { long l => l, string s => s, _ => null };
        }

        var schema = new JsonArray();
        using (var cmd = db.CreateCommand())
        {
            cmd.CommandText = "SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY name";
            using var r = cmd.ExecuteReader();
            while (r.Read())
            {
                schema.Add(new JsonArray(r.GetString(0), r.GetString(1), r.GetString(2), r.IsDBNull(3) ? null : r.GetString(3)));
            }
        }

        var tables = new JsonObject();
        foreach (var (table, key) in new[] { ("accounts", "id"), ("calendars", "account_id, id"), ("events", "account_id, calendar_id, id") })
        {
            var columns = new List<string> { "rowid" };
            using (var info = db.CreateCommand())
            {
                info.CommandText = $"PRAGMA table_info({table})";
                using var r = info.ExecuteReader();
                while (r.Read())
                {
                    columns.Add(r.GetString(1));
                }
            }

            var rows = new JsonArray();
            if (columns.Count > 1)
            {
                using var cmd = db.CreateCommand();
                cmd.CommandText = $"SELECT {string.Join(", ", columns.Select(c => $"typeof({c}), {c}"))} FROM {table} ORDER BY {key}";
                using var r = cmd.ExecuteReader();
                while (r.Read())
                {
                    var row = new JsonArray();
                    for (int i = 0; i < columns.Count; i++)
                    {
                        string type = r.GetString(2 * i);
                        JsonNode? value = type switch
                        {
                            "integer" => r.GetInt64(2 * i + 1),
                            "real" => r.GetDouble(2 * i + 1),
                            "text" => r.GetString(2 * i + 1),
                            "blob" => Convert.ToHexString(r.GetFieldValue<byte[]>(2 * i + 1)).ToLowerInvariant(),
                            _ => null,
                        };
                        row.Add(new JsonArray(type, value));
                    }

                    rows.Add(row);
                }
            }

            tables[table] = new JsonObject { ["columns"] = new JsonArray(columns.Select(c => (JsonNode)c).ToArray()), ["rows"] = rows };
        }

        return new JsonObject
        {
            ["user_version"] = Scalar("PRAGMA user_version"),
            ["journal_mode"] = Scalar("PRAGMA journal_mode"),
            ["schema"] = schema,
            ["tables"] = tables,
        };
    }
}
