// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using Dayflower.Core.Display;
using Dayflower.Core.Model;
using Dayflower.Core.Recurrence;
using Dayflower.Core.Reminders;

/// <summary>
/// Golden files for reminders (Dayflower.Core.Reminders): ReminderPlanner.Plan and Due, and InvitationWatch. Moments
/// are written with their own offset ("2026-11-06T08:50:00+01:00"), since the app saves FireAt as it is.
/// </summary>
internal static partial class Corpus
{
    /// <summary>
    /// An event in a reminders case, built as <see cref="ReminderCalendarEvent"/> does. <c>OrganizerIsSelf</c> null is
    /// no organiser, <c>SelfResponse</c> null no attendee entry of the user's; <c>Reminders</c> are "Popup 10" or
    /// "Email 30", the event's own list (its calendar's defaults are used when <c>UseDefault</c>).
    /// </summary>
    private sealed record ReminderEvent(
        string Account, string Calendar, string Id, string? Uid, string Status, string Kind, string Start, string End,
        string? Zone, IReadOnlyList<string> Recurrence, string? RecurringEventId, string? OriginalStart,
        bool? OrganizerIsSelf, string? SelfResponse, bool SelfIsOrganizer, bool UseDefault, IReadOnlyList<string> Reminders);

    /// <summary>One occurrence given to the merger: its event (an index into the case's events) and its times.</summary>
    private sealed record ReminderOccurrence(int Event, string Start, string End, string? OriginalStart);

    private sealed record ReminderCalendarDefaults(string Account, string Calendar, IReadOnlyList<string> Reminders);

    /// <summary>One PlannedReminder; <c>Occurrence</c> is the index of its merged occurrence.</summary>
    private sealed record ReminderPlanned(
        int Occurrence, string Kind, int MinutesBefore, string FireAt, string EventEnd, string OccurrenceKey, string Key);

    /// <summary>
    /// ReminderPlanner.Due over the plan's reminders at the indexes in <c>Plan</c> (repeats and any order allowed),
    /// with the keys in <c>Shown</c>; <c>Due</c> is what it returned, as indexes into the plan.
    /// </summary>
    private sealed record ReminderDueCall(string Now, IReadOnlyList<string> Shown, IReadOnlyList<int> Plan, IReadOnlyList<int>? Due = null);

    /// <summary>
    /// ReminderPlanner.Plan, viewed in <c>Zone</c>, with <c>Culture</c> as the current culture when given. The
    /// occurrences are merged by DuplicateMerger.Merge with accounts ordered as <c>AccountOrder</c> lists them (others
    /// last); <c>Merged</c> is each merged occurrence's copies as indexes into <c>Occurrences</c>, primary first. An
    /// occurrence is a meeting when its primary event's ID is in <c>Meetings</c>; a calendar not in <c>Defaults</c> has
    /// no default reminders. <c>Offsets</c> has the wall-clock times .NET placed in the zone (all-day starts and ends
    /// of primaries) and the instants it gave. <c>Error</c> is the exception .NET threw.
    /// </summary>
    private sealed record ReminderPlanCase(
        string Name, string Zone, string? Culture, bool StartingNow, IReadOnlyList<string> Meetings,
        IReadOnlyList<ReminderCalendarDefaults> Defaults, IReadOnlyList<string> AccountOrder,
        IReadOnlyList<ReminderEvent> Events, IReadOnlyList<ReminderOccurrence> Occurrences, IReadOnlyList<string> Merged,
        IReadOnlyList<string> Offsets, IReadOnlyList<ReminderPlanned>? Reminders, string? Error,
        IReadOnlyList<ReminderDueCall>? Due);

    /// <summary>
    /// One InvitationWatch.FindNew call over the case's events at the indexes in <c>Events</c>: what it announced (as
    /// indexes into the case's events), or the exception it threw, and the known invitations and seeded accounts after
    /// it, sorted.
    /// </summary>
    private sealed record InvitationStep(
        IReadOnlyList<int> Events, IReadOnlyList<string> Synced, IReadOnlyList<int>? Announced = null,
        IReadOnlyList<string>? Known = null, IReadOnlyList<string>? Seeded = null, string? Error = null);

    /// <summary>
    /// InvitationWatch at <c>Now</c>: each event's Key, and IsOpen as "true", "false" or the exception thrown, then the
    /// FindNew calls in order, starting from <c>Known</c> and <c>Seeded</c>. <c>Offsets</c> has each series' zone
    /// offsets at its start, at Now and a year later. <c>Ahead</c> has, for each event, the start and end of the first
    /// occurrence the resolver finds in the year from Now, as IsOpen looks for one ("start end"): null for a one-off
    /// event, a series with none, or where .NET throws.
    /// </summary>
    private sealed record InvitationCase(
        string Name, string Now, IReadOnlyList<ReminderEvent> Events, IReadOnlyList<string> Known,
        IReadOnlyList<string> Seeded, IReadOnlyList<string> Offsets, IReadOnlyList<string> Keys,
        IReadOnlyList<string> Open, IReadOnlyList<string?> Ahead, IReadOnlyList<InvitationStep> Steps);

    private static void RecordReminders(string folder)
    {
        var plans = new List<ReminderPlanCase>();
        ReminderPlanCases(plans, due: false);
        Write(folder, "reminders-plan", plans);
        var due = new List<ReminderPlanCase>();
        ReminderPlanCases(due, due: true);
        Write(folder, "reminders-due", due);
        Write(folder, "reminders-invitations", InvitationCases());
    }

    // ---- ReminderPlanner ----------------------------------------------------------------------------------------

    /// <summary>The Plan cases, or with <paramref name="due"/> the Due ones.</summary>
    private static void ReminderPlanCases(List<ReminderPlanCase> cases, bool due)
    {
        ReminderCalendarDefaults[] tenMinutes = [new("google:1", "primary", ["Popup 10"])];

        void Add(
            string name, ReminderEvent[] events, ReminderOccurrence[]? occurrences = null, (string From, string To)? resolve = null,
            string zone = Warsaw, bool startingNow = false, string[]? meetings = null, ReminderCalendarDefaults[]? defaults = null,
            string[]? accountOrder = null, string? culture = null, ReminderDueCall[]? calls = null)
        {
            if (due != calls is not null)
            {
                return;
            }

            var built = events.Select(ReminderCalendarEvent).ToList();
            if (resolve is { } range)
            {
                occurrences = OccurrenceResolver.Resolve(built, At(range.From), At(range.To))
                    .Select(o => new ReminderOccurrence(
                        built.FindIndex(e => ReferenceEquals(e, o.Event)), ReminderText(o.Start), ReminderText(o.End),
                        o.OriginalStart is null ? null : ReminderText(o.OriginalStart)))
                    .ToArray();
            }

            occurrences ??= events.Select((e, i) => new ReminderOccurrence(i, e.Start, e.End, e.OriginalStart)).ToArray();
            var given = occurrences
                .Select(o => new EventOccurrence(
                    built[o.Event], Time(o.Start, events[o.Event].Zone), Time(o.End, events[o.Event].Zone),
                    o.OriginalStart is null ? null : Time(o.OriginalStart, events[o.Event].Zone)))
                .ToList();
            accountOrder ??= [];
            meetings ??= [];
            defaults ??= [];
            var merged = DuplicateMerger.Merge(given, a => Array.IndexOf(accountOrder, a) is var i and >= 0 ? i : int.MaxValue);
            var groups = merged
                .Select(m => string.Join(' ', m.Copies.Select(c => given.FindIndex(o => ReferenceEquals(o, c)))))
                .ToList();

            var tz = Zone(zone);
            var offsets = new List<string>();
            foreach (var time in merged.SelectMany(m => new[] { m.Primary.Start, m.Primary.End }))
            {
                if (time.Date is not { } day)
                {
                    continue;
                }

                var midnight = day.ToDateTime(TimeOnly.MinValue);
                offsets.Add(WallOffset(zone, tz, midnight));
                if (tz.IsInvalidTime(midnight))
                {
                    offsets.Add(WallOffset(zone, tz, midnight.AddHours(1)));
                }

                offsets.Add(InstantOffset(zone, tz, LocalDays.StartUtc(day, tz)));
            }

            IReadOnlyList<PlannedReminder> plan;
            try
            {
                CultureInfo.CurrentCulture = culture is null ? CultureInfo.InvariantCulture : new CultureInfo(culture);
                plan = ReminderPlanner.Plan(
                    merged,
                    (account, calendar) => defaults.FirstOrDefault(d => d.Account == account && d.Calendar == calendar)
                        ?.Reminders.Select(ReminderOf).ToList() ?? [],
                    m => meetings.Contains(m.Primary.Event.Key.EventId),
                    startingNow,
                    tz);
            }
            catch (ArgumentException e)
            {
                cases.Add(new ReminderPlanCase(
                    name, zone, culture, startingNow, meetings, defaults, accountOrder, events, occurrences, groups, offsets,
                    null, e.GetType().Name, null));
                return;
            }
            finally
            {
                CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
            }

            var reminders = plan
                .Select(r => new ReminderPlanned(
                    merged.ToList().FindIndex(m => ReferenceEquals(m, r.Occurrence)), r.Kind.ToString(), r.MinutesBefore,
                    ReminderMoment(r.FireAt), ReminderMoment(r.EventEnd), r.OccurrenceKey, r.Key))
                .ToList();
            var dueCalls = calls?
                .Select(c => c with
                {
                    Due = ReminderPlanner.Due(c.Plan.Select(i => plan[i]), c.Shown.ToHashSet(), At(c.Now))
                        .Select(r => plan.ToList().FindIndex(p => ReferenceEquals(p, r)))
                        .ToList(),
                })
                .ToList();
            cases.Add(new ReminderPlanCase(
                name, zone, culture, startingNow, meetings, defaults, accountOrder, events, occurrences, groups, offsets,
                reminders, null, dueCalls));
        }

        ReminderDueCall Call(string now, int planned, params string[] shown) => new(now, shown, Enumerable.Range(0, planned).ToList());

        // The C# tests' own cases (ReminderPlannerTests).
        ReminderEvent Meeting(string id = "m", string account = "google:1", string? response = null) =>
            ReminderMeeting(id, "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00", account: account) with
            {
                Uid = id + "@google.com",
                SelfResponse = response,
            };
        var daily = ReminderMeeting("daily", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00") with
        {
            Recurrence = ["RRULE:FREQ=DAILY;COUNT=3"],
        };
        var moved = ReminderMeeting("daily_20261103T080000Z", "2026-11-03T14:00:00+01:00", "2026-11-03T14:15:00+01:00") with
        {
            RecurringEventId = "daily",
            OriginalStart = "2026-11-03T09:00:00+01:00",
        };

        Add("test: event using defaults gets its calendar's reminders", [Meeting()], defaults: tenMinutes);
        Add("test: event with its own reminders uses only the popup ones",
            [ReminderPopups(Meeting(), "Popup 30", "Email 60", "Popup 5")], defaults: tenMinutes);
        Add("test: event with reminders turned off gets none", [ReminderPopups(Meeting())], defaults: tenMinutes);
        Add("test: declined events don't remind", [Meeting(response: "Declined")], startingNow: true, meetings: ["m"], defaults: tenMinutes);
        Add("test: all-day reminder counts from local midnight",
            [ReminderPopups(ReminderMeeting("trip", "2026-11-09", "2026-11-10"), "Popup 900")], defaults: tenMinutes);
        Add("test: all-day event using defaults gets none", [ReminderMeeting("holiday", "2026-11-11", "2026-11-12")], defaults: tenMinutes);
        Add("test: meeting on two accounts reminds once per distinct time",
            [ReminderPopups(Meeting(account: "google:w"), "Popup 10", "Popup 1"), ReminderPopups(Meeting(account: "google:p"), "Popup 10")],
            accountOrder: ["google:w", "google:p"],
            defaults: [new("google:w", "primary", ["Popup 10"]), new("google:p", "primary", ["Popup 10"])]);
        Add("test: meetings get a starting-now alert", [Meeting()], startingNow: true, meetings: ["m"], defaults: tenMinutes);
        Add("test: no starting-now alert when a reminder is already at the start",
            [ReminderPopups(Meeting(), "Popup 0")], startingNow: true, meetings: ["m"], defaults: tenMinutes);
        Add("test: no starting-now alert for what isn't a meeting", [Meeting()], startingNow: true, defaults: tenMinutes);
        Add("test: each occurrence of a series has its own reminders", [daily],
            resolve: ("2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z"), defaults: tenMinutes);
        Add("test: a moved occurrence, planned before the move", [daily],
            resolve: ("2026-11-03T00:00:00Z", "2026-11-04T00:00:00Z"), defaults: tenMinutes);
        Add("test: a moved occurrence, planned after the move", [daily, moved],
            resolve: ("2026-11-03T00:00:00Z", "2026-11-04T00:00:00Z"), defaults: tenMinutes);

        Add("test: due skips what was shown and events that have ended", [Meeting("a"), Meeting("b")], defaults: tenMinutes,
            calls:
            [
                Call("2026-11-06T09:05:00Z", 2, "google:1|primary|a|2026-11-06T09:00:00Z@10"),
                Call("2026-11-06T09:31:00Z", 2),
                Call("2026-11-06T08:49:00Z", 2),
            ]);
        Add("test: missed reminders catch up with only the latest per occurrence",
            [ReminderPopups(Meeting(), "Popup 30", "Popup 10")], startingNow: true, meetings: ["m"], defaults: tenMinutes,
            calls: [Call("2026-11-06T09:05:00Z", 3)]);
        Add("test: a moved occurrence reminds again at its new time", [daily, moved],
            resolve: ("2026-11-03T00:00:00Z", "2026-11-04T00:00:00Z"), defaults: tenMinutes,
            calls: [Call("2026-11-03T13:55:00+01:00", 1, "google:1|primary|daily|2026-11-03T08:00:00Z@10")]);

        // Keys: stored in reminders.json, so their text must carry over exactly.
        var change = ReminderPopups(ReminderMeeting("s_1", "2026-11-03T09:00:00+01:00", "2026-11-03T09:15:00+01:00"), "Popup 10") with
        {
            RecurringEventId = "s",
            OriginalStart = "2026-11-03T08:00:00Z",
        };
        Add("key: separators, spaces and other letters in the IDs",
            [ReminderPopups(ReminderMeeting("a|b@c d ąę 😀", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00",
                account: "google:1|x@y", calendar: "Zespół Ż@group.calendar.example.com"), "Popup 10")],
            startingNow: true, meetings: ["a|b@c d ąę 😀"]);
        Add("key: a year below 1000",
            [ReminderPopups(ReminderMeeting("old", "0999-03-01T10:00:00+01:00", "0999-03-01T10:30:00+01:00", zone: null), "Popup 10")]);
        Add("key: a fraction of a second stays in the time and leaves the key",
            [ReminderPopups(ReminderMeeting("f", "2026-11-06T10:00:00.1234567+01:00", "2026-11-06T10:30:00.5+01:00"), "Popup 10")],
            startingNow: true, meetings: ["f"]);
        Add("key: a changed occurrence at its original instant, written in another offset, keeps the plain key", [change]);
        Add("key: a changed occurrence moved to another day",
            [change with { Start = "2026-11-04T15:00:00+01:00", End = "2026-11-04T15:15:00+01:00" }]);
        Add("key: a timed occurrence moved to a whole day",
            [change with { Start = "2026-11-05", End = "2026-11-06", Reminders = ["Popup 600"] }]);
        Add("key: a whole-day occurrence moved to a time",
            [change with { OriginalStart = "2026-11-03" }]);
        Add("key: a whole-day occurrence moved to another day",
            [change with { OriginalStart = "2026-11-03", Start = "2026-11-04", End = "2026-11-05", Reminders = ["Popup 900"] }]);
        Add("key: a changed occurrence without its original start", [change with { OriginalStart = null }]);
        Add("key: an event with an original start but no series",
            [change with { RecurringEventId = null, Start = "2026-11-04T09:00:00+01:00", End = "2026-11-04T09:15:00+01:00" }]);
        Add("key: four weeks and a million minutes",
            [ReminderPopups(ReminderMeeting("long", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 40320", "Popup 1000000")]);
        foreach (string culture in new[] { "fa-IR", "ar-SA", "th-TH", "hi-IN", "pl-PL" })
        {
            Add($"key: the same under the {culture} culture",
                [ReminderPopups(ReminderMeeting("c", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10", "Popup 1000000"),
                 ReminderPopups(ReminderMeeting("d", "2026-11-09", "2026-11-10"), "Popup 900")],
                startingNow: true, meetings: ["c"], culture: culture);
        }

        // Which reminders count.
        ReminderEvent Copy(string account, string? response, params string[] reminders) =>
            ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00", account: account), reminders) with
            {
                Uid = "m@example.com",
                SelfResponse = response,
            };
        Add("list: the same reminder twice counts once",
            [ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10", "Popup 10", "Popup 5")]);
        Add("list: negative and email reminders are left out",
            [ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup -5", "Email 10", "Popup 15")]);
        Add("list: every copy's reminders, in the order first seen",
            [Copy("work", null, "Popup 10", "Popup 1"), Copy("personal", null, "Popup 5", "Popup 10")], accountOrder: ["work", "personal"]);
        Add("list: a declined copy's reminders are left out",
            [Copy("work", "Accepted", "Popup 10"), Copy("personal", "Declined", "Popup 30")], accountOrder: ["personal", "work"]);
        Add("list: an organiser's declined copy comes first, so nothing reminds",
            [Copy("work", "Declined", "Popup 10") with { OrganizerIsSelf = true }, Copy("personal", "Accepted", "Popup 30")],
            accountOrder: ["personal", "work"]);
        Add("list: every copy declined",
            [Copy("work", "Declined", "Popup 10"), Copy("personal", "Declined", "Popup 30")], accountOrder: ["work", "personal"]);
        Add("list: each copy using defaults gets its own calendar's",
            [Copy("work", null) with { UseDefault = true, Calendar = "w" }, Copy("personal", null) with { UseDefault = true, Calendar = "p" }],
            accountOrder: ["work", "personal"],
            defaults: [new("work", "w", ["Popup 10"]), new("personal", "p", ["Popup 15", "Popup 10", "Email 5"]), new("work", "primary", ["Popup 99"])]);
        Add("list: a calendar without defaults gives none", [ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00")]);
        Add("list: a whole-day series using defaults gets none",
            [ReminderMeeting("weekly", "2026-11-02", "2026-11-03") with { Recurrence = ["RRULE:FREQ=WEEKLY;COUNT=2"] }],
            resolve: ("2026-11-01T00:00:00Z", "2026-11-20T00:00:00Z"), defaults: tenMinutes);
        Add("list: a timed event given a whole-day occurrence uses defaults and starts at midnight",
            [ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00")],
            occurrences: [new(0, "2026-11-06", "2026-11-07", null)], startingNow: true, meetings: ["m"], defaults: tenMinutes);
        Add("list: a whole-day event given a timed occurrence gets no defaults, but a starting-now alert",
            [ReminderMeeting("m", "2026-11-06", "2026-11-07")],
            occurrences: [new(0, "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00", null)], startingNow: true, meetings: ["m"],
            defaults: tenMinutes);
        Add("list: a cancelled event doesn't remind",
            [ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00") with { Status = "Cancelled" }, "Popup 10")],
            startingNow: true, meetings: ["m"]);
        Add("list: tentative and unanswered invitations remind",
            [ReminderPopups(ReminderMeeting("t", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00") with { SelfResponse = "Tentative" }, "Popup 10"),
             ReminderPopups(ReminderMeeting("n", "2026-11-06T11:00:00+01:00", "2026-11-06T11:30:00+01:00") with { SelfResponse = "NeedsAction" }, "Popup 10")]);
        Add("list: nothing to plan", []);

        // The starting-now alert.
        Add("starting now: turned off", [ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00")],
            meetings: ["m"], defaults: tenMinutes);
        Add("starting now: not for a whole-day meeting",
            [ReminderPopups(ReminderMeeting("m", "2026-11-06", "2026-11-07"), "Popup 60")], startingNow: true, meetings: ["m"]);
        Add("starting now: a meeting with only email reminders",
            [ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Email 10")],
            startingNow: true, meetings: ["m"]);
        Add("starting now: a declined copy's reminder at the start doesn't stop it",
            [Copy("work", "Accepted", "Popup 10"), Copy("personal", "Declined", "Popup 0")], accountOrder: ["work", "personal"],
            startingNow: true, meetings: ["m"]);

        // Order.
        Add("order: equal times written in two offsets keep the order given",
            [ReminderPopups(ReminderMeeting("b", "2026-11-06T09:00:00Z", "2026-11-06T09:30:00Z"), "Popup 10"),
             ReminderPopups(ReminderMeeting("a", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10"),
             ReminderPopups(ReminderMeeting("c", "2026-11-06T04:00:00-05:00", "2026-11-06T04:30:00-05:00"), "Popup 10")]);
        Add("order: several events' reminders by time",
            [ReminderPopups(ReminderMeeting("x", "2026-11-06T10:00:00+01:00", "2026-11-06T11:00:00+01:00"), "Popup 60", "Popup 5"),
             ReminderPopups(ReminderMeeting("y", "2026-11-06T10:30:00+01:00", "2026-11-06T11:00:00+01:00"), "Popup 45"),
             ReminderPopups(ReminderMeeting("z", "2026-11-06T09:00:00Z", "2026-11-06T09:30:00Z"), "Popup 0")],
            startingNow: true, meetings: ["x", "y", "z"]);

        // Whole days start at midnight in the viewer's zone.
        ReminderEvent Day(string first, string afterLast, params string[] reminders) =>
            ReminderPopups(ReminderMeeting("day", first, afterLast), reminders);
        Add("midnight: Warsaw on the spring change", [Day("2026-03-29", "2026-03-30", "Popup 900")]);
        Add("midnight: the day after the spring change, two days and 15 hours before",
            [Day("2026-03-30", "2026-03-31", "Popup 2880", "Popup 900")]);
        Add("midnight: Warsaw on the autumn change", [Day("2026-10-25", "2026-10-26", "Popup 900", "Popup 60")]);
        Add("midnight: days across the autumn change end at the last midnight", [Day("2026-10-24", "2026-10-27", "Popup 0")]);
        Add("midnight: Santiago, where midnight is skipped", [Day("2026-09-06", "2026-09-07", "Popup 60", "Popup 0")],
            zone: "America/Santiago");
        Add("midnight: the Azores, where midnight happens twice", [Day("2026-10-25", "2026-10-26", "Popup 30")], zone: "Atlantic/Azores");
        Add("midnight: Kiritimati, 14 hours ahead", [Day("2026-11-06", "2026-11-07", "Popup 900")], zone: "Pacific/Kiritimati");
        Add("midnight: Pago Pago, 11 hours behind", [Day("2026-11-06", "2026-11-07", "Popup 900")], zone: "Pacific/Pago_Pago");
        Add("midnight: Kathmandu, a quarter-hour offset", [Day("2026-11-06", "2026-11-07", "Popup 900")], zone: "Asia/Kathmandu");
        Add("midnight: UTC", [Day("2026-11-06", "2026-11-07", "Popup 900")], zone: "Etc/UTC");
        Add("midnight: the viewer's zone, not the event's", [Day("2026-11-06", "2026-11-07", "Popup 60")], zone: NewYork);
        Add("midnight: a timed start and a whole-day end", [Day("2026-11-06T10:00:00+01:00", "2026-11-08", "Popup 10")]);
        Add("midnight: a whole-day start and a timed end", [Day("2026-11-06", "2026-11-07T12:00:00+01:00", "Popup 60")]);
        Add("zone data: Vancouver on 2 November 2026", [Day("2026-11-02", "2026-11-03", "Popup 60")], zone: "America/Vancouver");

        // The ends of the range: .NET throws before its first moment, on the clock in the time's own offset and in UTC.
        ReminderEvent Early(string start, string end, params string[] reminders) =>
            ReminderPopups(ReminderMeeting("early", start, end, zone: null), reminders);
        Add("range: five minutes before .NET's first moment", [Early("0001-01-01T00:05:00Z", "0001-01-01T00:30:00Z", "Popup 5")]);
        Add("range: ten minutes before .NET's first moment", [Early("0001-01-01T00:05:00Z", "0001-01-01T00:30:00Z", "Popup 10")]);
        Add("range: behind UTC, the clock goes before the year 1",
            [Early("0001-01-01T00:05:00-05:00", "0001-01-01T00:30:00-05:00", "Popup 10")]);
        Add("range: ahead of UTC, the instant stays in the year 1",
            [Early("0001-01-01T10:00:00+09:00", "0001-01-01T10:30:00+09:00", "Popup 30")]);
        Add("range: ahead of UTC, the instant goes before the year 1",
            [Early("0001-01-01T10:00:00+09:00", "0001-01-01T10:30:00+09:00", "Popup 61")]);
        Add("range: the first day ahead of UTC, at its start", [Day("0001-01-01", "0001-01-02", "Popup 0")], zone: "Etc/GMT-9");
        Add("range: the first day ahead of UTC, a minute before", [Day("0001-01-01", "0001-01-02", "Popup 1")], zone: "Etc/GMT-9");
        Add("range: the most minutes there are",
            [ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10", "Popup 2147483647")]);
        Add("range: one occurrence out of range fails the whole plan",
            [ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10"),
             Early("0001-01-01T00:05:00Z", "0001-01-01T00:30:00Z", "Popup 10")]);
        Add("range: the last days in Warsaw with no reminders", [ReminderMeeting("day", "9999-12-30", "9999-12-31")], defaults: tenMinutes);
        Add("range: the last days in Warsaw, ending past jiff's last moment", [Day("9999-12-30", "9999-12-31", "Popup 60")]);
        Add("range: a meeting, then the last days in Warsaw ending past jiff's last moment",
            [ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10"),
             Day("9999-12-30", "9999-12-31", "Popup 60")]);
        Add("range: the last day 12 hours behind UTC, starting past jiff's last moment",
            [Day("9999-12-31", "9999-12-31", "Popup 60")], zone: "Etc/GMT+12");
        Add("range: the last day in Warsaw, starting past jiff's last moment, its reminder and end before it",
            [Day("9999-12-31", "9999-12-30", "Popup 60")]);
        Add("range: the last day in Warsaw, starting past jiff's last moment, with a timed end before it",
            [Day("9999-12-31", "9999-12-30T12:00:00Z", "Popup 120")]);
        Add("range: the days before in Warsaw", [Day("9999-12-29", "9999-12-30", "Popup 60")]);
        Add("range: the last days 14 hours ahead of UTC", [Day("9999-12-30", "9999-12-31", "Popup 60")], zone: "Etc/GMT-14");
        Add("range: a meeting just before jiff's last moment",
            [ReminderPopups(ReminderMeeting("m", "9999-12-30T21:00:00Z", "9999-12-30T22:00:00Z", zone: null), "Popup 10")],
            startingNow: true, meetings: ["m"]);

        // Twins of the cases decided as before the year 1: the same events 400 years (one Gregorian cycle, whole weeks)
        // later, where C# doesn't throw, so the Rust test can check its decided output against C#'s mapped back. The
        // reminder 2,147,483,647 minutes before a 2026 event still falls before the year 1 400 years later, so that
        // twin is 2,400 years (six cycles) later. Fixed offsets only, so the offsets are the same in both years.
        Add("twin: range: ten minutes before .NET's first moment, 400 years later",
            [Early("0401-01-01T00:05:00Z", "0401-01-01T00:30:00Z", "Popup 10")]);
        Add("twin: range: behind UTC, the clock goes before the year 1, 400 years later",
            [Early("0401-01-01T00:05:00-05:00", "0401-01-01T00:30:00-05:00", "Popup 10")]);
        Add("twin: range: ahead of UTC, the instant goes before the year 1, 400 years later",
            [Early("0401-01-01T10:00:00+09:00", "0401-01-01T10:30:00+09:00", "Popup 61")]);
        Add("twin: range: the first day ahead of UTC, a minute before, 400 years later",
            [Day("0401-01-01", "0401-01-02", "Popup 1")], zone: "Etc/GMT-9");
        Add("twin: range: the most minutes there are, 2,400 years later",
            [ReminderPopups(ReminderMeeting("m", "4426-11-06T10:00:00+01:00", "4426-11-06T10:30:00+01:00"), "Popup 10", "Popup 2147483647")]);
        Add("twin: range: one occurrence out of range fails the whole plan, 400 years later",
            [ReminderPopups(ReminderMeeting("m", "2426-11-06T10:00:00+01:00", "2426-11-06T10:30:00+01:00"), "Popup 10"),
             Early("0401-01-01T00:05:00Z", "0401-01-01T00:30:00Z", "Popup 10")]);

        // Due.
        var meeting = ReminderPopups(ReminderMeeting("m", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10");
        Add("due: at the very time, and not once the event has ended", [meeting], startingNow: true, meetings: ["m"],
            calls:
            [
                Call("2026-11-06T08:49:59Z", 2), Call("2026-11-06T08:50:00Z", 2), Call("2026-11-06T09:29:59Z", 2),
                Call("2026-11-06T09:30:00Z", 2),
            ]);
        Add("due: now written in another offset", [meeting], calls: [Call("2026-11-06T03:50:00-05:00", 1), Call("2026-11-06T09:49:59+01:00", 1)]);
        Add("due: a shown key in other letters doesn't count", [meeting],
            calls: [Call("2026-11-06T08:55:00Z", 1, "GOOGLE:1|PRIMARY|M|2026-11-06T09:00:00Z@10"), Call("2026-11-06T08:55:00Z", 1, "google:1|primary|m|2026-11-06T09:00:00Z@10")]);
        Add("due: by time, whatever order they're given in",
            [ReminderPopups(ReminderMeeting("a", "2026-11-06T10:00:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10"),
             ReminderPopups(ReminderMeeting("b", "2026-11-06T09:30:00+01:00", "2026-11-06T10:30:00+01:00"), "Popup 10"),
             ReminderPopups(ReminderMeeting("c", "2026-11-06T09:00:00Z", "2026-11-06T09:30:00Z"), "Popup 10")],
            calls:
            [
                new("2026-11-06T09:05:00Z", [], [0, 1, 2]), new("2026-11-06T09:05:00Z", [], [2, 1, 0]),
                new("2026-11-06T09:05:00Z", [], [1, 0, 2]),
            ]);
        Add("due: the same reminder given twice comes out once", [meeting], calls: [new("2026-11-06T09:00:00Z", [], [0, 0])]);
        var series = ReminderPopups(ReminderMeeting("s", "2026-11-03T09:00:00+01:00", "2026-11-03T09:15:00+01:00"), "Popup 10", "Popup 5") with
        {
            Recurrence = ["RRULE:FREQ=DAILY;COUNT=3"],
        };
        Add("due: two of one occurrence at the same time, the first given wins", [series, change with { Reminders = ["Popup 10", "Popup 5"] }],
            occurrences:
            [
                new(0, "2026-11-03T09:00:00+01:00", "2026-11-03T09:15:00+01:00", "2026-11-03T09:00:00+01:00"),
                new(1, "2026-11-03T09:00:00+01:00", "2026-11-03T09:15:00+01:00", "2026-11-03T08:00:00Z"),
            ],
            calls:
            [
                new("2026-11-03T07:52:00Z", [], [0, 1, 2, 3]), new("2026-11-03T07:52:00Z", [], [1, 0, 3, 2]),
                new("2026-11-03T07:57:00Z", [], [0, 1, 2, 3]), new("2026-11-03T07:57:00Z", [], [3, 2, 1, 0]),
            ]);
        Add("due: whole days that end before they start are never due", [Day("2026-11-06", "2026-11-05", "Popup 60")],
            calls: [Call("2026-11-05T22:30:00Z", 1)]);
        Add("due: nothing planned", [], calls: [Call("2026-11-06T09:00:00Z", 0, "google:1|primary|m|2026-11-06T09:00:00Z@10")]);
    }

    /// <summary>A year after <paramref name="now"/>, as IsOpen looks ahead, or null where .NET throws.</summary>
    private static DateTimeOffset? ReminderYearLater(DateTimeOffset now)
    {
        try
        {
            return now.AddYears(1);
        }
        catch (ArgumentOutOfRangeException)
        {
            return null;
        }
    }

    private static ReminderEvent ReminderMeeting(
        string id, string start, string end, string? zone = Warsaw, string account = "google:1", string calendar = "primary") =>
        new(account, calendar, id, null, "Confirmed", "Default", start, end, zone, [], null, null, null, null, false, true, []);

    /// <summary>The event with its own reminders instead of its calendar's.</summary>
    private static ReminderEvent ReminderPopups(ReminderEvent e, params string[] reminders) =>
        e with { UseDefault = false, Reminders = reminders };

    private static CalendarEvent ReminderCalendarEvent(ReminderEvent e) => new()
    {
        Key = new EventKey(e.Account, e.Calendar, e.Id),
        ICalUid = e.Uid,
        Summary = e.Id,
        Status = Enum.Parse<EventStatus>(e.Status),
        Kind = Enum.Parse<EventKind>(e.Kind),
        Start = Time(e.Start, e.Zone),
        End = Time(e.End, e.Zone),
        Recurrence = e.Recurrence,
        RecurringEventId = e.RecurringEventId,
        OriginalStart = e.OriginalStart is null ? null : Time(e.OriginalStart, e.Zone),
        Organizer = e.OrganizerIsSelf is { } isSelf ? new EventPerson("organiser@example.com", null, isSelf) : null,
        Attendees = e.SelfResponse is { } response
            ? [new Attendee("me@example.com", null, Enum.Parse<AttendeeResponse>(response), true, e.SelfIsOrganizer, false, false, null)]
            : [],
        Reminders = new ReminderSettings(e.UseDefault, e.Reminders.Select(ReminderOf).ToList()),
    };

    private static Reminder ReminderOf(string text) => text.Split(' ') is [var method, var minutes]
        ? new Reminder(Enum.Parse<ReminderMethod>(method), int.Parse(minutes, CultureInfo.InvariantCulture))
        : throw new FormatException($"{text} isn't a method and minutes");

    /// <summary>A time as <see cref="Time"/> reads it back: a day, or the moment in its own offset.</summary>
    private static string ReminderText(EventTime time) =>
        time.Date is { } day ? Text(day) : ReminderMoment(time.DateTime!.Value);

    /// <summary>"2026-11-06T08:50:00+01:00": a moment in its own offset, fractions of a second only where there are some.</summary>
    private static string ReminderMoment(DateTimeOffset moment) =>
        moment.ToString("yyyy-MM-dd'T'HH:mm:ss.FFFFFFFzzz", CultureInfo.InvariantCulture);

    // ---- InvitationWatch ----------------------------------------------------------------------------------------

    private static List<InvitationCase> InvitationCases()
    {
        var cases = new List<InvitationCase>();
        void Add(string name, string now, ReminderEvent[] events, string[] known, string[] seeded, params (int[] Events, string[] Synced)[] steps)
        {
            var at = At(now);
            var built = events.Select(ReminderCalendarEvent).ToList();
            var offsets = new List<string>();
            foreach (var e in built.Where(e => e.IsSeries && e.Start.TimeZone is not null))
            {
                var tz = Zone(e.Start.TimeZone!);
                if (e.Start.DateTime is { } start)
                {
                    offsets.Add(InstantOffset(e.Start.TimeZone!, tz, start));
                }

                offsets.Add(InstantOffset(e.Start.TimeZone!, tz, at));
                if (ReminderYearLater(at) is { } later)
                {
                    offsets.Add(InstantOffset(e.Start.TimeZone!, tz, later));
                }
            }

            var ahead = built
                .Select(e => e.IsSeries && ReminderYearLater(at) is { } later
                    && OccurrenceResolver.Resolve([e], at, later) is [var first, ..]
                    ? $"{ReminderText(first.Start)} {ReminderText(first.End)}"
                    : null)
                .ToList();
            var open = built.Select(e =>
            {
                try
                {
                    return InvitationWatch.IsOpen(e, at) ? "true" : "false";
                }
                catch (ArgumentException ex)
                {
                    return ex.GetType().Name;
                }
            }).ToList();

            var knownNow = known.ToHashSet();
            var seededNow = seeded.ToHashSet();
            var results = new List<InvitationStep>();
            foreach (var (indexes, synced) in steps)
            {
                IReadOnlyList<int>? announced = null;
                string? error = null;
                try
                {
                    announced = InvitationWatch.FindNew(indexes.Select(i => built[i]), at, knownNow, seededNow, synced)
                        .Select(e => built.FindIndex(b => ReferenceEquals(b, e)))
                        .ToList();
                }
                catch (ArgumentException ex)
                {
                    error = ex.GetType().Name;
                }

                results.Add(new InvitationStep(
                    indexes, synced, announced, knownNow.Order(StringComparer.Ordinal).ToList(),
                    seededNow.Order(StringComparer.Ordinal).ToList(), error));
            }

            cases.Add(new InvitationCase(
                name, now, events, known, seeded, offsets, built.Select(InvitationWatch.Key).ToList(), open, ahead, results));
        }

        const string noon = "2026-11-06T12:00:00+01:00";
        string[] one = ["google:1"], both = ["google:1", "google:2"];
        ReminderEvent Invite(string id, string start, string end, string response = "NeedsAction", string account = "google:1",
                             string? uid = null, params string[] recurrence) =>
            ReminderMeeting(id, start, end, account: account, calendar: "me@example.com") with
            {
                Uid = uid ?? id + "@google.com",
                OrganizerIsSelf = false,
                SelfResponse = response,
                Recurrence = recurrence,
            };
        ReminderEvent Next(string id, string response = "NeedsAction") =>
            Invite(id, "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00", response);

        // The C# tests' own cases (InvitationWatchTests).
        Add("test: announces new unanswered invitations once", noon, [Next("a")], [], one, ([0], one), ([0], one));
        Add("test: answered, past and own events are not announced", noon,
            [Next("answered", "Accepted"), Invite("past", "2026-11-01T10:00:00+01:00", "2026-11-01T11:00:00+01:00"),
             ReminderMeeting("own", "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00")],
            [], one, ([0, 1, 2], one));
        Add("test: a repeating invitation with occurrences ahead is announced", noon,
            [Invite("weekly", "2026-10-01T10:00:00+02:00", "2026-10-01T11:00:00+02:00", recurrence: "RRULE:FREQ=WEEKLY")],
            [], one, ([0], one));
        Add("test: a repeating invitation whose rule can't be read is not announced", noon,
            [Invite("broken", "2026-10-01T10:00:00+02:00", "2026-10-01T11:00:00+02:00", recurrence: "RRULE:FREQ=SOMETIMES"), Next("fine")],
            [], one, ([0, 1], one));
        Add("test: a newly added account is remembered without announcing", noon,
            [Next("old") with { Account = "google:2" }, Invite("new", "2026-11-11T10:00:00+01:00", "2026-11-11T11:00:00+01:00", account: "google:2")],
            [], one, ([0], both), ([0, 1], both));
        Add("test: a meeting on two accounts is announced once", noon,
            [Next("a") with { Uid = "same@google.com" }, Next("b") with { Uid = "same@google.com", Account = "google:2" }],
            [], both, ([0, 1], both));
        Add("test: an invitation answered and then reset is announced again", noon,
            [Next("a"), Next("a", "Accepted")], [], one, ([0], one), ([1], one), ([0], one));

        // Which invitations are open.
        Add("open: each answer", noon,
            [Next("needs"), Next("accepted", "Accepted"), Next("tentative", "Tentative"), Next("declined", "Declined")],
            [], one, ([0, 1, 2, 3], one));
        Add("open: who organises it", noon,
            [Next("mine") with { OrganizerIsSelf = true, SelfIsOrganizer = true },
             Next("organiser marked as me only") with { OrganizerIsSelf = true },
             Next("attendee marked as organiser only") with { SelfIsOrganizer = true },
             Next("not invited") with { SelfResponse = null }, Next("no organiser") with { OrganizerIsSelf = null }],
            [], one, ([0, 1, 2, 3, 4], one));
        Add("open: cancelled", noon, [Next("cancelled") with { Status = "Cancelled" }, Next("tentative") with { Status = "Tentative" }],
            [], one, ([0, 1], one));
        Add("open: special kinds", noon,
            [Next("default"), Next("away") with { Kind = "OutOfOffice" }, Next("focus") with { Kind = "FocusTime" },
             Next("where") with { Kind = "WorkingLocation" }, Next("birthday") with { Kind = "Birthday" },
             Next("gmail") with { Kind = "FromGmail" }],
            [], one, ([0, 1, 2, 3, 4, 5], one));
        Add("open: a changed occurrence isn't announced on its own", noon,
            [Next("weekly_20261110T090000Z") with { RecurringEventId = "weekly", OriginalStart = "2026-11-10T10:00:00+01:00" }],
            [], one, ([0], one));
        Add("open: the end of a one-off event", noon,
            [Invite("ends now", "2026-11-06T11:00:00+01:00", "2026-11-06T12:00:00+01:00"),
             Invite("ends a second later", "2026-11-06T11:00:00+01:00", "2026-11-06T12:00:01+01:00"),
             Invite("under way", "2026-11-06T11:00:00+01:00", "2026-11-06T13:00:00+01:00"),
             Invite("ends now elsewhere", "2026-11-06T05:00:00-05:00", "2026-11-06T06:00:00-05:00")],
            [], one, ([0, 1, 2, 3], one));
        Add("open: a whole day, a second before its latest end", "2026-11-06T13:59:59Z",
            [Invite("day", "2026-11-05", "2026-11-06")], [], one, ([0], one));
        Add("open: a whole day, at its latest end", "2026-11-06T14:00:00Z",
            [Invite("day", "2026-11-05", "2026-11-06")], [], one, ([0], one));

        // Series: an occurrence in the year from now.
        ReminderEvent Weekly(string id, string start, string end, string rule = "RRULE:FREQ=WEEKLY") =>
            Invite(id, start, end, recurrence: rule);
        Add("series: ended by UNTIL", noon,
            [Weekly("until", "2026-09-01T10:00:00+02:00", "2026-09-01T11:00:00+02:00", "RRULE:FREQ=WEEKLY;UNTIL=20261001T000000Z")],
            [], one, ([0], one));
        Add("series: the first occurrence more than a year away", noon,
            [Weekly("later", "2027-11-07T10:00:00+01:00", "2027-11-07T11:00:00+01:00")], [], one, ([0], one));
        Add("series: the first occurrence exactly a year away", noon,
            [Weekly("year", "2027-11-06T12:00:00+01:00", "2027-11-06T13:00:00+01:00")], [], one, ([0], one));
        Add("series: the first occurrence a second within the year", noon,
            [Weekly("just", "2027-11-06T11:59:59+01:00", "2027-11-06T12:59:59+01:00")], [], one, ([0], one));
        Add("series: an occurrence under way", noon,
            [Weekly("twice", "2026-11-05T11:30:00+01:00", "2026-11-05T12:30:00+01:00", "RRULE:FREQ=DAILY;COUNT=2"),
             Weekly("once", "2026-11-05T11:30:00+01:00", "2026-11-05T12:30:00+01:00", "RRULE:FREQ=DAILY;COUNT=1")],
            [], one, ([0, 1], one));
        Add("series: whole days", noon,
            [Weekly("days", "2026-11-02", "2026-11-03", "RRULE:FREQ=WEEKLY;COUNT=2"),
             Weekly("past days", "2026-10-26", "2026-10-27", "RRULE:FREQ=WEEKLY;COUNT=2")],
            [], one, ([0, 1], one));
        Add("series: in New York", noon,
            [Weekly("six", "2026-10-01T10:00:00-04:00", "2026-10-01T11:00:00-04:00", "RRULE:FREQ=WEEKLY;COUNT=6") with { Zone = NewYork },
             Weekly("seven", "2026-10-01T10:00:00-04:00", "2026-10-01T11:00:00-04:00", "RRULE:FREQ=WEEKLY;COUNT=7") with { Zone = NewYork }],
            [], one, ([0, 1], one));

        // A year from now is a year on the clock in now's own offset.
        Add("year: from 29 February, ahead of UTC", "2028-02-29T02:00:00+05:00",
            [Weekly("outside", "2029-02-28T00:00:00Z", "2029-02-28T01:00:00Z", "RRULE:FREQ=YEARLY") with { Zone = "Etc/UTC" },
             Weekly("inside", "2029-02-27T20:00:00Z", "2029-02-27T21:00:00Z", "RRULE:FREQ=YEARLY") with { Zone = "Etc/UTC" }],
            [], one, ([0, 1], one));
        Add("year: to 29 February, behind UTC", "2028-02-28T22:00:00-05:00",
            [Weekly("outside", "2029-03-01T03:00:00Z", "2029-03-01T04:00:00Z", "RRULE:FREQ=YEARLY") with { Zone = "Etc/UTC" },
             Weekly("inside", "2029-02-28T12:00:00Z", "2029-02-28T13:00:00Z", "RRULE:FREQ=YEARLY") with { Zone = "Etc/UTC" }],
            [], one, ([0, 1], one));
        Add("year: a year from now runs past jiff's last moment", "9998-12-31T12:00:00Z",
            [Weekly("weekly", "9998-12-01T10:00:00Z", "9998-12-01T11:00:00Z") with { Zone = "Etc/UTC" },
             Invite("once", "9999-01-04T10:00:00Z", "9999-01-04T11:00:00Z") with { Zone = "Etc/UTC" }],
            [], one, ([1], one), ([0, 1], one));
        Add("year: a year from now past jiff's last moment, series that have ended", "9998-12-31T12:00:00Z",
            [Weekly("ended", "9998-12-01T10:00:00Z", "9998-12-01T11:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=99981215T000000Z") with { Zone = "Etc/UTC" },
             Weekly("never", "9998-12-01T10:00:00Z", "9998-12-01T11:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=20261001T000000Z") with { Zone = "Etc/UTC" }],
            [], one, ([0, 1], one));
        Add("year: a year from now past jiff's last moment, whole days", "9998-12-31T12:00:00Z",
            [Weekly("days", "9998-12-01", "9998-12-02"),
             Weekly("ended days", "9998-12-01", "9998-12-02", "RRULE:FREQ=WEEKLY;UNTIL=99981215")],
            [], one, ([0, 1], one));
        Add("year: the only occurrence ahead is past jiff's last moment", "9998-12-31T12:00:00Z",
            [Weekly("yearly", "9998-12-30T23:00:00Z", "9998-12-30T23:30:00Z", "RRULE:FREQ=YEARLY") with { Zone = "Etc/UTC" }],
            [], one, ([0], one));
        Add("year: the only occurrence ahead ends past jiff's last moment", "9998-12-31T12:00:00Z",
            [Weekly("yearly", "9998-12-30T21:30:00Z", "9998-12-30T22:30:00Z", "RRULE:FREQ=YEARLY") with { Zone = "Etc/UTC" }],
            [], one, ([0], one));
        Add("year: whole days, the year ahead just past jiff's last moment", "9998-12-30T22:30:00Z",
            [Weekly("days", "9998-12-01", "9998-12-02")],
            [], one, ([0], one));
        Add("year: the only occurrence ahead at jiff's last whole second", "9998-12-30T22:00:01Z",
            [Weekly("yearly", "9998-12-30T22:00:00Z", "9998-12-30T22:00:00Z", "RRULE:FREQ=YEARLY") with { Zone = "Etc/UTC" }],
            [], one, ([0], one));
        Add("year: a weekly whole day in late December 9999, which C# loses", "9998-12-29T00:00:00Z",
            [Weekly("days", "9999-12-29", "9999-12-30")], [], one, ([0], one));
        Add("year: a year from now in 9999 on the clock, past it in UTC", "9998-12-31T23:00:00-05:00",
            [Weekly("weekly", "9998-12-01T10:00:00Z", "9998-12-01T11:00:00Z") with { Zone = "Etc/UTC" },
             Invite("once", "9999-01-04T10:00:00Z", "9999-01-04T11:00:00Z") with { Zone = "Etc/UTC" }],
            [], one, ([1], one), ([0, 1], one));
        Add("year: a year from now within jiff's range, whole days", "9998-12-29T00:00:00Z",
            [Weekly("days", "9998-12-01", "9998-12-02"),
             Weekly("weekly", "9998-12-01T10:00:00Z", "9998-12-01T11:00:00Z") with { Zone = "Etc/UTC" }],
            [], one, ([0, 1], one));
        Add("year: now in the last year", "9999-03-01T00:00:00Z",
            [Weekly("weekly", "9999-01-04T10:00:00Z", "9999-01-04T11:00:00Z") with { Zone = "Etc/UTC" },
             Invite("once", "9999-03-04T10:00:00Z", "9999-03-04T11:00:00Z") with { Zone = "Etc/UTC" }],
            ["google:1|me@example.com|kept"], one, ([1], one), ([0, 1], both), ([1, 0], both));
        Add("year: now on the first day", "0001-01-01T12:00:00Z",
            [Weekly("weekly", "0001-01-01T13:00:00Z", "0001-01-01T14:00:00Z") with { Zone = "Etc/UTC" },
             Weekly("long", "0001-01-01T13:00:00Z", "0001-01-02T14:00:00Z") with { Zone = "Etc/UTC" }],
            [], one, ([0, 1], one));

        // What is announced, once per meeting, by start.
        Add("announce: by start, ties in the order given", noon,
            [Next("t1"), Invite("d", "2026-11-10", "2026-11-11"), Invite("t2", "2026-11-10T09:00:00Z", "2026-11-10T10:00:00Z"),
             Invite("t0", "2026-11-08T10:00:00+01:00", "2026-11-08T11:00:00+01:00"), Invite("d0", "2026-11-09", "2026-11-10")],
            [], one, ([0, 1, 2, 3, 4], one));
        Add("announce: copies with one UID but different starts, the first given wins", noon,
            [Invite("late", "2026-11-12T10:00:00+01:00", "2026-11-12T11:00:00+01:00", uid: "same@example.com"),
             Invite("early", "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00", uid: "same@example.com", account: "google:2")],
            [], both, ([0, 1], both), ([1, 0], both));
        Add("announce: empty UIDs count as one", noon, [Next("a") with { Uid = "" }, Next("b") with { Uid = "" }], [], one, ([0, 1], one));
        Add("announce: a UID equal to another invitation's key", noon,
            [Next("a") with { Uid = null }, Next("b") with { Uid = "google:1|me@example.com|a" }], [], one, ([0, 1], one));
        Add("announce: without UIDs, by key", noon, [Next("a") with { Uid = null }, Next("b") with { Uid = null }], [], one, ([0, 1], one));
        Add("announce: a whole day from the year 1", noon,
            [Invite("ancient", "0001-01-01", "2027-01-01")], [], one, ([0], one));
        Add("announce: a whole day from the year 1 beside another", noon,
            [Next("a"), Invite("ancient", "0001-01-01", "2027-01-01")], [], one, ([0, 1], one));
        Add("announce: a whole day from the year 1 in an account not seen yet", noon,
            [Next("a"), Invite("ancient", "0001-01-01", "2027-01-01", account: "google:2")], [], one, ([0, 1], one), ([1], both));
        Add("announce: a whole day from the year 1 already known", noon,
            [Invite("ancient", "0001-01-01", "2027-01-01")], ["google:1|me@example.com|ancient"], one, ([0], one));

        // What is remembered.
        Add("state: accounts are compared exactly", noon, [Next("a")], [], ["Google:1"], ([0], one), ([0], one));
        Add("state: every open invitation is known, from accounts not seeded too", noon,
            [Next("a"), Next("b") with { Account = "google:2" }, Next("c", "Accepted")],
            ["google:1|me@example.com|c", "google:1|me@example.com|gone"], one, ([0, 1, 2], one));
        Add("state: seeded accounts are replaced by the synced ones", noon,
            [Next("a"), Next("b") with { Account = "google:3" }, Next("c") with { Account = "google:3" }],
            [], ["google:1", "google:3"], ([0], one), ([0, 1], one), ([0, 1], ["google:1", "google:3"]), ([0, 1, 2], ["google:1", "google:3"]));
        Add("state: the same invitation twice", noon, [Next("a"), Next("a")], [], one, ([0, 1], one));
        Add("state: nothing to look at", noon, [], ["google:1|me@example.com|a"], one, ([], []));

        // Twins of the decided invitation cases, checked against C#'s output for them in the Rust test: the year-1 case
        // 400 years later and the case C# loses in 9999 400 years earlier (one Gregorian cycle, whole weeks), and each
        // series whose only occurrence ahead lies past jiff's last moment with an UNTIL a second before that occurrence.
        Add("twin: announce: a whole day from the year 1 beside another, 400 years later", "2426-11-06T12:00:00+01:00",
            [Invite("a", "2426-11-10T10:00:00+01:00", "2426-11-10T11:00:00+01:00"), Invite("ancient", "0401-01-01", "2427-01-01")],
            [], one, ([0, 1], one));
        Add("twin: year: a weekly whole day in late December 9999, which C# loses, 400 years earlier", "9598-12-29T00:00:00Z",
            [Weekly("days", "9599-12-29", "9599-12-30")], [], one, ([0], one));
        Add("twin: year: the only occurrence ahead is past jiff's last moment, ending a second before it", "9998-12-31T12:00:00Z",
            [Weekly("yearly", "9998-12-30T23:00:00Z", "9998-12-30T23:30:00Z", "RRULE:FREQ=YEARLY;UNTIL=99991230T225959Z") with { Zone = "Etc/UTC" }],
            [], one, ([0], one));
        Add("twin: year: the only occurrence ahead ends past jiff's last moment, ending a second before it", "9998-12-31T12:00:00Z",
            [Weekly("yearly", "9998-12-30T21:30:00Z", "9998-12-30T22:30:00Z", "RRULE:FREQ=YEARLY;UNTIL=99991230T212959Z") with { Zone = "Etc/UTC" }],
            [], one, ([0], one));
        return cases;
    }
}
