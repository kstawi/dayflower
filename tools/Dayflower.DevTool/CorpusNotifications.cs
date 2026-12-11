// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Runtime.InteropServices;
using Microsoft.Windows.AppNotifications;
using Microsoft.Windows.AppNotifications.Builder;

/// <summary>
/// Golden files for notifications (the app's NotificationService): the payload the Windows App SDK's builder writes
/// for each kind of notification, and the tag and group it's shown with. NotificationService shows what it builds
/// and only when registered, so the builder calls of ShowReminder, ShowInvitation and ShowNotice are copied here, call
/// for call; the payload itself comes from the real AppNotificationBuilder. Nothing is shown.
/// </summary>
internal static partial class Corpus
{
    private sealed record NotificationReminder(
        string Id, string Title, string When, string? Detail, string? JoinLabel, bool KeepOnScreen, bool OfferSnooze);

    private sealed record NotificationInvitation(string Key, string Title, string When, string? From);

    private sealed record NotificationNotice(string Title, string Text);

    /// <summary>
    /// One notification: its input (one of <c>Reminder</c>, <c>Invitation</c> and <c>Notice</c>), and the payload, tag
    /// and group, or the exception the builder threw. A tag that isn't whole UTF-16 text (the last 64 units of a key
    /// can start halfway through a character) is given as its UTF-16 units in <c>TagUtf16</c> instead.
    /// </summary>
    private sealed record NotificationCase(
        string Name, NotificationReminder? Reminder, NotificationInvitation? Invitation, NotificationNotice? Notice,
        string? Payload, string? Tag, IReadOnlyList<int>? TagUtf16, string? Group, string? Error);

    private const string NotificationId = "0123456789ABCDEF";

    private static void RecordNotifications(string folder)
    {
        var reminders = new List<(string Name, NotificationReminder Toast)>
        {
            ("reminder: title and time only", new(NotificationId, "Team sync", "In 5 minutes · 10:00 – 10:30", null, null, false, false)),
            ("reminder: with a detail", new(NotificationId, "Team sync", "In 5 minutes · 10:00 – 10:30", "Room 4", null, false, false)),
            ("reminder: an empty detail is left out", new(NotificationId, "Team sync", "Starting now · 10:00 – 10:30", "", null, false, false)),
            ("reminder: kept on screen", new(NotificationId, "Team sync", "In 5 minutes · 10:00 – 10:30", null, null, true, false)),
            ("reminder: Join", new(NotificationId, "Team sync", "In 5 minutes · 10:00 – 10:30", "Google Meet", "Join Google Meet", false, false)),
            ("reminder: an empty Join label still makes a button", new(NotificationId, "Team sync", "In 5 minutes · 10:00 – 10:30", null, "", false, false)),
            ("reminder: Snooze", new(NotificationId, "Team sync", "In 5 minutes · 10:00 – 10:30", null, null, false, true)),
            ("reminder: everything", new(NotificationId, "Team sync", "Started 2 minutes ago · 10:00 – 10:30", "Zoom", "Join Zoom", true, true)),
            ("reminder: characters escaped in text", new(NotificationId, "Q&A <draft> \"quoted\" 'single' ; = % &amp;", "Tomorrow · All day", "Room 1 & 2 > 3", null, false, false)),
            ("reminder: & in the Join label", new(NotificationId, "Team sync", "Now", null, "Join A&B", false, false)),
            ("reminder: < in the Join label", new(NotificationId, "Team sync", "Now", null, "Join <now>", false, false)),
            ("reminder: > in the Join label", new(NotificationId, "Team sync", "Now", null, "Join >", false, false)),
            ("reminder: \" in the Join label", new(NotificationId, "Team sync", "Now", null, "Join \"A\"", false, false)),
            ("reminder: ' in the Join label", new(NotificationId, "Team sync", "Now", null, "Join A's", false, false)),
            ("reminder: ; = % in the Join label", new(NotificationId, "Team sync", "Now", null, "Join ; = %", false, false)),
            ("reminder: a control character in the title", new(NotificationId, "Team\u0001sync", "Now", null, null, false, false)),
            ("reminder: a tab and line break in the title", new(NotificationId, "Team\tsync\r\nnext", "Now", null, null, false, false)),
            ("reminder: characters escaped in arguments", new("a;b=c%d&e<f>g\"h'i", "Team sync", "In 5 minutes · 10:00 – 10:30", null, "Join", false, true)),
            ("reminder: escapes already in the id", new("%3B%25%3D;%", "Team sync", "In 5 minutes · 10:00 – 10:30", null, null, false, false)),
            ("reminder: non-ASCII text", new(NotificationId, "Spotkanie zespołu – Łódź 会議 🎉", "Za 5 minut · 10:00 – 10:30", "Salle ü", "Dołącz 🎥", false, true)),
            ("reminder: empty title and id", new("", "", "", null, null, false, false)),
        };

        int Length(string title) => BuildReminder(new(NotificationId, title, "Now", null, null, false, false)).Payload.Length;
        int room = 5120 - Length("");
        reminders.Add(("reminder: payload at the limit", new(NotificationId, new string('x', room), "Now", null, null, false, false)));
        reminders.Add(("reminder: payload one over the limit", new(NotificationId, new string('x', room + 1), "Now", null, null, false, false)));
        reminders.Add(("reminder: escaped characters count towards the limit", new(NotificationId, new string('&', 1100), "Now", null, null, false, false)));
        reminders.Add(("reminder: a whole reminder over the limit", new(NotificationId, new string('t', 1500), new string('w', 1500), new string('d', 1500), "Join", true, true)));

        var invitations = new List<(string Name, NotificationInvitation Toast)>
        {
            ("invitation: from someone", new("account-1|team@example.com|evt123", "Planning", "Tomorrow · 10:00 – 11:00", "Ada Example")),
            ("invitation: no organiser", new("account-1|team@example.com|evt123", "Planning", "Tomorrow · 10:00 – 11:00", null)),
            ("invitation: an empty organiser is left out", new("account-1|team@example.com|evt123", "Planning", "Tomorrow · 10:00 – 11:00", "")),
            ("invitation: an empty title", new("account-1|team@example.com|evt123", "", "", null)),
            ("invitation: a key of 64 units", new(new string('k', 62) + "|z", "Planning", "Tomorrow · 10:00 – 11:00", null)),
            ("invitation: a key of 65 units keeps the last 64", new("A" + new string('k', 62) + "|z", "Planning", "Tomorrow · 10:00 – 11:00", null)),
            ("invitation: a realistic long key", new("109876543210987654321|team.calendar@group.calendar.example.com|abcdefghijklmnopqrstuv0123", "Planning", "Fri, 13 Nov · 09:00 – 09:30", "Ada Example")),
            ("invitation: a character outside the BMP split at the cut", new(new string('x', 10) + "🎉" + new string('y', 63), "Planning", "Tomorrow · 10:00 – 11:00", null)),
            ("invitation: a character outside the BMP just inside the cut", new(new string('x', 10) + "🎉" + new string('y', 62), "Planning", "Tomorrow · 10:00 – 11:00", null)),
            ("invitation: characters escaped", new("a|b;c=d%e|f&g<h>\"i'j", "R&D \"sync\"", "Today · 15:00 – 16:00", "O'Brien <ob@example.com>")),
            ("invitation: non-ASCII text", new("account-1|zespół@example.com|evt456", "Przegląd 🎉", "Jutro · 10:00 – 11:00", "Łucja Przykład")),
        };

        var notices = new List<(string Name, NotificationNotice Toast)>
        {
            ("notice: still running", new("Dayflower is still running", "It keeps reminding you about events in the background. Open it from Start; to quit, use Quit in Settings.")),
            ("notice: more invitations", new("More invitations", "3 more invitations are waiting in Dayflower.")),
            ("notice: invitation not found", new("Invitation not found", "It may have been cancelled or moved. Open Dayflower to see your calendar.")),
            ("notice: couldn't answer", new("Couldn't answer “Planning & review”", "Not allowed. You can't change this event's attendees.")),
            ("notice: escaped characters", new("A & B <c>", "\"d\" 'e' ; = %")),
            ("notice: empty", new("", "")),
        };

        var cases = new List<NotificationCase>();
        foreach (var (name, toast) in reminders)
        {
            cases.Add(Notification(name, () => BuildReminder(toast)) with { Reminder = toast });
        }

        foreach (var (name, toast) in invitations)
        {
            cases.Add(Notification(name, () => BuildInvitation(toast)) with { Invitation = toast });
        }

        foreach (var (name, toast) in notices)
        {
            cases.Add(Notification(name, () => BuildNotice(toast)) with { Notice = toast });
        }

        Write(folder, "notifications", cases);
    }

    private static NotificationCase Notification(string name, Func<AppNotification> build)
    {
        try
        {
            var notification = build();
            bool whole = !HasLoneSurrogate(notification.Tag);
            return new NotificationCase(
                name, null, null, null, notification.Payload,
                notification.Tag.Length == 0 ? null : whole ? notification.Tag : null,
                notification.Tag.Length == 0 || whole ? null : notification.Tag.Select(c => (int)c).ToList(),
                notification.Group.Length == 0 ? null : notification.Group,
                null);
        }
        catch (COMException ex)
        {
            return new NotificationCase(name, null, null, null, null, null, null, null, $"{ex.GetType().Name} 0x{ex.HResult:X8}");
        }
    }

    private static bool HasLoneSurrogate(string text)
    {
        for (int i = 0; i < text.Length; i++)
        {
            if (char.IsHighSurrogate(text[i]) && i + 1 < text.Length && char.IsLowSurrogate(text[i + 1]))
            {
                i++;
            }
            else if (char.IsSurrogate(text[i]))
            {
                return true;
            }
        }

        return false;
    }

    // Copied from NotificationService.ShowReminder, without showing it.
    private static AppNotification BuildReminder(NotificationReminder toast)
    {
        var builder = new AppNotificationBuilder()
            .AddArgument("action", "open")
            .AddArgument("id", toast.Id)
            .AddText(toast.Title)
            .AddText(toast.When);
        if (toast.Detail is { Length: > 0 } detail)
        {
            builder.AddText(detail);
        }

        if (toast.KeepOnScreen)
        {
            builder.SetScenario(AppNotificationScenario.Reminder);
        }

        if (toast.JoinLabel is { } join)
        {
            builder.AddButton(new AppNotificationButton(join).AddArgument("action", "join").AddArgument("id", toast.Id));
        }

        if (toast.OfferSnooze)
        {
            builder.AddComboBox(new AppNotificationComboBox("snooze")
                    .AddItem("1", "1 minute")
                    .AddItem("5", "5 minutes")
                    .AddItem("10", "10 minutes")
                    .AddItem("15", "15 minutes")
                    .AddItem("start", "Until it starts")
                    .SetSelectedItem("5"))
                .AddButton(new AppNotificationButton("Snooze").AddArgument("action", "snooze").AddArgument("id", toast.Id));
        }

        builder.AddButton(new AppNotificationButton("Dismiss").AddArgument("action", "dismiss").AddArgument("id", toast.Id));

        var notification = builder.BuildNotification();
        notification.Tag = toast.Id;
        notification.Group = "reminders";
        return notification;
    }

    // Copied from NotificationService.ShowInvitation, without showing it.
    private static AppNotification BuildInvitation(NotificationInvitation toast)
    {
        var builder = new AppNotificationBuilder()
            .AddArgument("action", "invite")
            .AddArgument("id", toast.Key)
            .AddText($"Invitation: {toast.Title}")
            .AddText(toast.When);
        if (toast.From is { Length: > 0 } from)
        {
            builder.AddText($"From {from}");
        }

        foreach (var (label, response) in new[] { ("Accept", "accepted"), ("Maybe", "tentative"), ("Decline", "declined") })
        {
            builder.AddButton(new AppNotificationButton(label)
                .AddArgument("action", "rsvp")
                .AddArgument("id", toast.Key)
                .AddArgument("response", response));
        }

        var notification = builder.BuildNotification();
        notification.Tag = toast.Key.Length > 64 ? toast.Key[^64..] : toast.Key;
        notification.Group = "invitations";
        return notification;
    }

    // Copied from NotificationService.ShowNotice, without showing it.
    private static AppNotification BuildNotice(NotificationNotice toast) =>
        new AppNotificationBuilder().AddArgument("action", "open").AddText(toast.Title).AddText(toast.Text).BuildNotification();
}
