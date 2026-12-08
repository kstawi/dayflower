// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Collections;
using System.Net;
using System.Reflection;
using System.Text;
using Dayflower.Core.Meetings;
using Dayflower.Core.Model;

/// <summary>
/// Golden files for the meeting links (MeetingLinkDetector and MeetingLink): the link each event gives, and how .NET's
/// Uri, UriBuilder, Uri.UnescapeDataString and WebUtility.HtmlDecode shape it on the way. Everything goes through the
/// public calls: an address in an event's conference data becomes a link whatever its host, so those cases show how Uri
/// reads any web address, and a meet.jit.si address in a description shows how the text around it is decoded and cut.
/// </summary>
/// <remarks>
/// A link records <c>Uri.OriginalString</c>, the text the app hands Windows to open (CsWinRT passes it), and the parts
/// the detector reads. Names starting "ip host:" or "non-ascii host:", and the address file's groups of the same names,
/// mark addresses whose host .NET rewrites. The sweeps over every code point list only what differs from the rule each
/// one states, and the recorder throws if .NET breaks a rule the Rust tests take for granted.
/// </remarks>
internal static partial class Corpus
{
    private const string Someone = "someone@example.com";

    private static readonly string?[] Emails =
        [null, "", " \t", "person@example.com", " team.lead+cal@example.com ", "zażółć@example.com", "a&authuser=1@example.com", "ä b@example.com"];

    private sealed record EntryPointCase(string Type, string Uri);

    private sealed record ConferenceCase(string? SolutionName, IReadOnlyList<EntryPointCase> EntryPoints);

    /// <summary>
    /// A link as C# gives it, with empty parts left out. ForAccount is what it opens for <see cref="Someone"/>, left out
    /// when that is <see cref="Uri"/> itself; ForAccountError is the message when it throws instead.
    /// </summary>
    private sealed record LinkCase(
        string Provider, string Uri, string Scheme, string? UserInfo, string Host, int Port, string AbsolutePath,
        string? Query, string? Fragment, string DisplayText, string? ForAccount, string? ForAccountError);

    /// <summary>A provider's names, the same for every link to it.</summary>
    private sealed record ProviderRow(string Provider, string ProviderName, string JoinLabel);

    /// <remarks>
    /// Exception is the type of what Find threw instead of giving a link: IndexOutOfRangeException where .NET's IPv6
    /// parser overruns (a decided difference, docs/RUST-PORT.md section 8).
    /// </remarks>
    private sealed record FindCase(
        string Name, string? Location, string? Description, string? HangoutLink, ConferenceCase? Conference, LinkCase? Link,
        string? Exception);

    private sealed record AccountCase(string? Email, string? Uri, string? Error);

    /// <summary>
    /// Recognize's link, and for a few Meet links what ForAccount opens for each of <see cref="Emails"/>; Exception as in
    /// <see cref="FindCase"/>.
    /// </summary>
    private sealed record RecognizeCase(string Name, string Url, LinkCase? Link, IReadOnlyList<AccountCase>? Accounts, string? Exception);

    /// <summary>An address as the only video entry point of an event's conference data, with no solution name.</summary>
    /// <remarks>
    /// MeetingNamed is what ForAccount opens for <see cref="Someone"/> when the solution name is "Team Meeting" instead,
    /// which makes an unknown address a Google Meet link that is written out again; MeetingNamedError is the message when
    /// it throws. Both are left out when there is no link or it opens the address as it is.
    /// </remarks>
    private sealed record AddressCase(string Group, string Uri, LinkCase? Link, string? MeetingNamed, string? MeetingNamedError);

    /// <summary>
    /// One ASCII character in each part of an address (<see cref="AddressOutcome"/>), and in a meet.jit.si link in a
    /// description (<see cref="TextOutcome"/>). A missing outcome is no link.
    /// </summary>
    private sealed record AsciiRow(
        int Ascii, string? Host, string? Path, string? Query, string? Fragment, string? UserInfo, string? Description);

    /// <summary>
    /// A percent escape in each part of an address: the part as Uri gives it, or missing for no link. Only escapes that
    /// don't come back as written are listed; the escapes tried are every byte in upper-case hex and every ASCII byte in
    /// lower-case hex.
    /// </summary>
    private sealed record EscapeRow(string Escape, string? Path, string? Query, string? Fragment, string? UserInfo);

    /// <summary>
    /// Code points <see cref="First"/> to <see cref="Last"/> give <see cref="Outcome"/> in a sweep, where it differs from
    /// the sweep's rule (see <see cref="SweepRows"/>).
    /// </summary>
    private sealed record SweepRow(string Sweep, int First, int Last, string Outcome);

    /// <summary>An HTML entity (or something like one) inside a meet.jit.si link in a description.</summary>
    private sealed record EntityRow(string Text, string? Description);

    /// <summary>
    /// Every host of <see cref="Length"/> characters from <see cref="Alphabet"/> (its first character varying slowest), as
    /// https://host/x: per host, "=" when Uri gives the host back as written, "-" when it rejects the address, and "*"
    /// when the host is <see cref="Hosts"/>[host].
    /// </summary>
    private sealed record HostRunRow(string Alphabet, int Length, string Outcomes, IReadOnlyDictionary<string, string>? Hosts);

    /// <summary>The code points (runs of hex "first-last") a sweep lists, all of them, as <see cref="Sweep"/> says.</summary>
    private sealed record CodePointsRow(string Sweep, string CodePoints);

    /// <summary>"%" followed by two characters in each part of an address: the part as Uri gives it, missing for no link.</summary>
    private sealed record PercentRow(string Body, string? Path, string? Query, string? Fragment, string? UserInfo);

    private static void RecordMeetings(string folder)
    {
        Write(folder, "meetings-find", MeetingFindCases());
        Write(folder, "meetings-recognize", MeetingRecognizeCases());
        Write(folder, "meetings-uri", MeetingAddressCases());
        Write(folder, "meetings-chars", MeetingCharacterRows());
    }

    private static List<FindCase> MeetingFindCases()
    {
        const string teamsInvite =
            "________________________________________________________________________________\n" +
            "Microsoft Teams meeting\nJoin on your computer, mobile app or room device\n" +
            "Click here to join the meeting<https://teams.microsoft.com/l/meetup-join/19%3ameeting_ZjQ1NmE4%40thread.v2/0?context=%7b%22Tid%22%3a%22a1b2%22%2c%22Oid%22%3a%22c3d4%22%7d>\n" +
            "Meeting ID: 312 456 789 012\nPasscode: Ab3cDe\n" +
            "Download Teams<https://www.microsoft.com/en-us/microsoft-teams/download-app> | Join on the web<https://www.microsoft.com/microsoft-teams/join-a-meeting>\n" +
            "Learn More<https://aka.ms/JoinTeamsMeeting> | Meeting options<https://teams.microsoft.com/meetingOptions/?organizerId=c3d4>";
        string[] otherServices =
        [
            "https://acme.webex.com/acme/j.php?MTID=m1234abcd5678", "https://acme.webex.com/meet/jdoe",
            "https://app.slack.com/huddle/T012AB3C4/C012AB3C4", "https://whereby.com/team-standup", "https://meet.goto.com/123456789",
            "https://global.gotomeeting.com/join/123456789", "https://meet.jit.si/DayflowerStandup", "https://chime.aws/1234567890",
            "https://zoom.us/my/jdoe", "https://acme.zoomgov.com/j/1612345678",
        ];
        string[] notMeetings =
        [
            "https://docs.google.com/spreadsheets/d/1tG99QD/edit?usp=sharing", "https://zoom.us/", "https://zoom.us/download",
            "https://teams.microsoft.com/", "https://www.microsoft.com/microsoft-teams/join-a-meeting", "https://meet.google.com/",
            "https://meet.google.com/new", "https://maps.google.com/?q=Warsaw", "Room 4, 2nd floor", "tel:+48-22-000-0000",
        ];

        var cases = new List<FindCase>
        {
            // MeetingLinkDetectorTests, one case per Find call.
            Found("test: Google_meet_from_conference_data", hangout: "https://meet.google.com/abc-defg-hij",
                  conference: Conf("Google Meet", ("video", "https://meet.google.com/abc-defg-hij"), ("phone", "tel:+48-22-000-0000"))),
            Found("test: Zoom_added_through_its_google_calendar_add_on", conference: Conf(
                "Zoom Meeting", ("video", "https://us02web.zoom.us/j/81234567890?pwd=aBcDeF123"), ("phone", "tel:+12063379723,,81234567890#"))),
            Found("test: Unknown_service_in_conference_data_still_counts", conference: Conf("Acme Video", ("video", "https://video.acme.example/r/123"))),
            Found("test: Conference_data_with_only_a_phone_number_falls_back_to_the_text", location: "https://acme.zoom.us/j/99887766554",
                  conference: Conf("Phone", ("phone", "tel:+1-555-0100"))),
            Found("test: Zoom_link_in_the_location", location: "https://us06web.zoom.us/j/84567890123?pwd=XyZ.1"),
            Found("test: Teams_invite_written_by_outlook", description: teamsInvite),
            Found("test: Newer_teams_links (https://teams.microsoft.com/meet/2345678901234?p=AbCdEfGh)",
                  description: "Join: https://teams.microsoft.com/meet/2345678901234?p=AbCdEfGh"),
            Found("test: Newer_teams_links (https://teams.live.com/meet/9876543210987?p=xYz123)",
                  description: "Join: https://teams.live.com/meet/9876543210987?p=xYz123"),
            Found("test: Link_wrapped_by_outlook_safe_links_is_unwrapped",
                  description: "https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2Fzoom.us%2Fj%2F96123456789%3Fpwd%3Dabc&data=05%7C01%7C&reserved=0"),
            Found("test: Link_wrapped_by_google_redirect_is_unwrapped",
                  description: "<a href=\"https://www.google.com/url?q=https%3A%2F%2Fmeet.google.com%2Fxyz-abcd-efg&amp;sa=D&amp;source=calendar\">Join</a>"),
        };
        cases.AddRange(otherServices.Select(url => Found($"test: Other_meeting_services ({url})", location: url)));
        cases.AddRange(notMeetings.Select(text => Found($"test: Things_that_arent_meetings ({text})", location: text, description: text)));
        cases.AddRange(
        [
            Found("test: Conference_data_beats_links_in_the_text", description: "Backup: https://zoom.us/j/111",
                  conference: Conf("Google Meet", ("video", "https://meet.google.com/abc-defg-hij"))),
            Found("test: Location_beats_description", location: "https://zoom.us/j/222", description: "https://meet.jit.si/Other"),
            Found("test: First_meeting_link_in_the_description_wins_and_trailing_punctuation_is_dropped",
                  description: "Agenda: https://docs.google.com/document/d/abc. Join here (https://zoom.us/j/333444555). Fallback https://meet.jit.si/X"),
            Found("test: Non_web_links_are_never_opened (conference data)", conference: Conf("Evil", ("video", "file:///C:/x.exe"))),

            // Conference data: the first video entry point only, its address unwrapped and classified, else the solution name.
            // Decided 2026-12-07: where .NET's IPv6 parser overruns (eight groups and an empty ninth before a prefix or zone),
            // Find throws IndexOutOfRangeException in C#; the Rust port finds no link.
            Found("decided: IPv6 parser overrun in conference data", conference: Conf(null, ("video", "https://[1:2:3:4:5:6:7:8:/64]/x"))),
            Found("decided: IPv6 parser overrun with a zone, in conference data",
                  conference: Conf(null, ("video", "https://[1:2:3:4:5:6:7:8:%z/64]/x"))),
            Found("decided: IPv6 parser overrun after a compressor, in conference data",
                  conference: Conf(null, ("video", "https://[::1:2:3:4:5:6:7:/64]/x"))),
            Found("decided: IPv6 parser overrun in a description", description: "Join https://[1:2:3:4:5:6:7:8:/64]/x"),
            // With other links about: C# still throws; the port reads on as past any address it can't read.
            Found("decided: IPv6 parser overrun in conference data, with a Zoom link in the location", location: "https://zoom.us/j/1",
                  conference: Conf(null, ("video", "https://[1:2:3:4:5:6:7:8:/64]/x"))),
            Found("decided: IPv6 parser overrun in a description, before a Zoom link",
                  description: "Join https://[1:2:3:4:5:6:7:8:/64]/x or https://zoom.us/j/1"),
            Found("decided: IPv6 parser overrun wrapped by safe links, in conference data", conference: Conf(null, ("video",
                "https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2F%5B1%3A2%3A3%3A4%3A5%3A6%3A7%3A8%3A%2F64%5D%2Fx"))),
            Found("decided: IPv6 parser overrun wrapped by a Google redirect in a description, before a Zoom link", description:
                "Join https://www.google.com/url?q=https%3A%2F%2F%5B1%3A2%3A3%3A4%3A5%3A6%3A7%3A8%3A%2F64%5D%2Fx or https://zoom.us/j/1"),

            Found("conference: no solution name, unknown service", conference: Conf(null, ("video", "https://video.example.com/r/1"))),
            Found("conference: empty solution name", conference: Conf("", ("video", "https://video.example.com/r/1"))),
            Found("conference: solution name ZOOM", conference: Conf("ZOOM", ("video", "https://video.example.com/r/1"))),
            Found("conference: solution name zoom meeting", conference: Conf("zoom meeting", ("video", "https://video.example.com/r/1"))),
            Found("conference: solution name Microsoft Teams Meeting", conference: Conf("Microsoft Teams Meeting", ("video", "https://video.example.com/r/1"))),
            Found("conference: solution name Zoom Teams, Zoom checked first", conference: Conf("Zoom Teams", ("video", "https://video.example.com/r/1"))),
            Found("conference: solution name Webex Meetings", conference: Conf("Webex Meetings", ("video", "https://video.example.com/r/1"))),
            Found("conference: solution name Google Meet, address not a meeting code", conference: Conf("Google Meet", ("video", "https://meet.google.com/"))),
            Found("conference: solution name with a long s never matches Teams", conference: Conf("Teamſ", ("video", "https://video.example.com/r/1"))),
            Found("conference: solution name in fullwidth letters", conference: Conf("ＺＯＯＭ", ("video", "https://video.example.com/r/1"))),
            Found("conference: classified address beats the solution name", conference: Conf("Zoom", ("video", "https://meet.jit.si/Standup"))),
            Found("bug: solution name Acme Meeting counts as Google Meet, and ForAccount adds authuser to its address",
                  conference: Conf("Acme Meeting", ("video", "https://video.acme.example/r/123"))),
            Found("bug: only the first video entry point is tried",
                  conference: Conf("Zoom", ("video", "mailto:standup@example.com"), ("video", "https://zoom.us/j/1"))),
            Found("conference: type Video is not video", location: "https://zoom.us/j/2", conference: Conf("Zoom", ("Video", "https://zoom.us/j/1"))),
            Found("conference: phone first, then video", conference: Conf("Zoom", ("phone", "tel:+1-555-0100"), ("video", "https://zoom.us/j/1"))),
            Found("conference: address with white space around it", conference: Conf("Zoom", ("video", " \t https://zoom.us/j/123?pwd=x \n"))),
            Found("conference: address wrapped by safe links", conference: Conf(null, ("video",
                "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fmeet.jit.si%2FTeam&data=x"))),
            Found("conference: http address", conference: Conf(null, ("video", "http://zoom.us/j/1"))),
            Found("conference: safe links value with code points Uri keeps escaped elsewhere", conference: Conf(null, ("video",
                "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fzoom.us%2Fj%2F1%3Fq%3D%EE%80%80%EF%BF%BF%C2%80%F3%B0%80%80%00%25"))),
            Found("conference: javascript address falls back to the Meet link", hangout: "https://meet.google.com/abc-defg-hij",
                  conference: Conf("Zoom", ("video", "javascript:alert(1)"))),
            Found("conference: empty address", conference: Conf("Zoom", ("video", ""))),
            Found("conference: rejected address falls back to the location", location: "https://meet.jit.si/Fallback",
                  conference: Conf("Zoom", ("video", "https://zoom.us:99999/j/1"))),
            Found("conference: entry points but none video", location: "https://meet.jit.si/Fallback", conference: Conf("Zoom")),
            Found("non-ascii host: conference address with a decomposed accent", conference: Conf(null, ("video", "https://Vide\u0301o.example/r/1"))),
            Found("ip host: conference address with an IPv6 host", conference: Conf(null, ("video", "https://[2001:DB8:0:0::1]:8443/r/1"))),
            Found("ip host: Meeting-named conference address with an IPv6 host, opened for an account",
                  conference: Conf("Team Meeting", ("video", "https://user@[::1]:8443/r/1?authuser=1#f"))),
            Found("ip host: conference address with a short IPv4 host", conference: Conf(null, ("video", "https://127.1/r/1"))),
            Found("non-ascii host: Meeting-named conference address with a decomposed accent, opened for an account",
                  conference: Conf("Team Meeting", ("video", "https://Vide\u0301o.example/r/1?x=1"))),

            // Google's Meet link.
            Found("hangout: Meet lookup link", hangout: "https://meet.google.com/lookup/abcdefghij"),
            Found("hangout: not a meeting code falls back to the location", location: "https://zoom.us/j/1", hangout: "https://meet.google.com/new"),
            Found("hangout: white space around it", hangout: " https://meet.google.com/abc-defg-hij\n"),
            Found("bug: ForAccount throws for a Meet link with a password and no user name", hangout: "https://:pw@meet.google.com/abc-defg-hij"),

            // Where a link in text ends.
            Found("text: white-space-only location falls back to the description", location: " \t\n", description: "https://zoom.us/j/1"),
            Found("text: location without a link falls back to the description", location: "Room 4", description: "https://zoom.us/j/1"),
            Found("text: no scheme", description: "zoom.us/j/1"),
            Found("text: scheme alone", description: "Join https:// now"),
            Found("text: space after the scheme", description: "https:// zoom.us/j/1"),
            Found("text: upper-case link", description: "JOIN: HTTPS://ZOOM.US/J/1"),
            Found("text: mixed-case scheme", description: "hTtP://meet.jit.si/X"),
            Found("text: long s is not s in the scheme", description: "httpſ://x.example/https://zoom.us/j/1"),
            Found("text: long s in the middle of the scheme", description: "Httpſ://zoom.us/j/1 and https://meet.jit.si/X"),
            Found("text: first meeting link among others", description:
                "Docs https://docs.google.com/document/d/x then https://example.com/y, then https://meet.jit.si/Z and https://zoom.us/j/1"),
            Found("text: rejected link, then a good one", description: "https://zoom.us:99999/j/1 https://zoom.us/j/2"),
            Found("text: link in angle brackets", description: "Join <https://zoom.us/j/1>"),
            Found("text: markdown link", description: "[Join](https://zoom.us/j/1)"),
            Found("text: markdown bold link", description: "**https://zoom.us/j/1**"),
            Found("text: link in parentheses then a full stop", description: "Call (https://zoom.us/j/1)."),
            Found("text: closing parenthesis inside the address is cut too", description: "https://zoom.us/j/1?pwd=(x)"),
            Found("text: every dropped character stacked", description: "https://zoom.us/j/1.,;:!?)]}*"),
            Found("text: single quote ends the link", description: "'https://zoom.us/j/1'"),
            Found("text: double quote ends the link", description: "\"https://zoom.us/j/1\""),
            Found("text: trailing slash, hash, ampersand and hyphen stay", description: "https://meet.jit.si/X/#&-"),
            Found("text: ideographic full stop stays", description: "https://zoom.us/j/1。"),
            Found("text: fullwidth comma stays", description: "会议链接：https://zoom.us/j/1，谢谢"),
            Found("text: no-break space ends the link", description: "https://zoom.us/j/1\u00A0next"),
            Found("text: line separator ends the link", description: "https://zoom.us/j/1\u2028next"),
            Found("text: ideographic space ends the link", description: "https://zoom.us/j/1\u3000next"),
            Found("text: next line character ends the link", description: "https://zoom.us/j/1\u0085next"),
            Found("text: tab and line breaks end the link", description: "https://zoom.us/j/1\r\nhttps://meet.jit.si/X"),
            Found("text: zero-width space stays", description: "https://zoom.us/j/1\u200Bnext"),
            Found("text: Mongolian vowel separator stays", description: "https://zoom.us/j/1\u180Enext"),
            Found("text: Polish text around a Jitsi room", description: "Spotkanie: https://meet.jit.si/Zespół_Ążęć — dołącz"),
            Found("text: Cyrillic text around a link", description: "Ссылка: https://zoom.us/j/1 — подключайтесь"),
            Found("text: emoji in a Jitsi room", description: "🎥 https://meet.jit.si/Team🎉 🎉"),
            Found("text: dot segments make a Zoom path", description: "https://zoom.us/x/../j/1"),
            Found("text: backslash in the path", description: "https://zoom.us/j\\1"),
            Found("text: backslash after the host", description: "https://zoom.us\\j\\1"),
            Found("text: escaped letters make a Zoom path", description: "https://zoom.us/%4A/1"),
            Found("text: upper-case Meet code", description: "https://meet.google.com/ABC-DEFG-HIJ"),
            Found("text: Meet code with a trailing slash", description: "https://meet.google.com/abc-defg-hij/"),
            Found("text: Meet code with an escaped line break", description: "https://meet.google.com/abc-defg-hij%0A"),

            // HTML: the description is decoded before links are looked for.
            Found("html: anchor with escaped ampersands", description: "<a href=\"https://zoom.us/j/1?pwd=a&amp;x=1\">Join</a>"),
            Found("html: escaped angle brackets end the link", description: "&lt;https://zoom.us/j/1&gt;"),
            Found("html: escaped no-break space ends the link", description: "https://zoom.us/j/1&nbsp;next"),
            Found("html: escaped quote ends the link", description: "https://zoom.us/j/1&quot;>Join"),
            Found("html: escaped colon makes the scheme", description: "https&#58;//zoom.us/j/1"),
            Found("html: escaped colon with a space", description: "https&# 58;//zoom.us/j/1"),
            Found("html: escaped colon with a plus sign", description: "https&#+58;//zoom.us/j/1"),
            Found("html: escaped colon in hex", description: "https&#x3A;//zoom.us/j/1"),
            Found("html: escaped colon in upper-case hex", description: "https&#X3a;//zoom.us/j/1"),
            Found("html: escaped colon with a trailing NUL", description: "https&#58\u0000;//zoom.us/j/1"),
            Found("html: escaped surrogate stays as written", description: "https://meet.jit.si/a&#xD800;b"),
            Found("html: escaped emoji", description: "https://meet.jit.si/a&#x1F600;b"),
            Found("html: doubly escaped ampersand is decoded once", description: "https://zoom.us/j/1?a=1&amp;amp;b=2"),
            Found("html: ampersand before another is plain text", description: "https://zoom.us/j/1?a=1&b&amp;c=2"),
            Found("html: escaped ellipsis and arrow stay in the link", description: "https://meet.jit.si/a&hellip;b&rarr;"),
            Found("html: link inside a paragraph with entities", description:
                "<p>Spotkanie&nbsp;zespołu: <a href=\"https://meet.jit.si/Zesp%C3%B3%C5%82\">https://meet.jit.si/Zespół</a></p>"),

            // Redirect wrappers.
            Found("unwrap: upper-case safe links host", description:
                "https://NAM12.SAFELINKS.PROTECTION.OUTLOOK.COM/?url=https%3A%2F%2Fzoom.us%2Fj%2F1&data=x"),
            Found("unwrap: upper-case parameter name is not url", description:
                "https://nam12.safelinks.protection.outlook.com/?URL=https%3A%2F%2Fzoom.us%2Fj%2F1"),
            Found("unwrap: first url parameter wins", description:
                "https://nam12.safelinks.protection.outlook.com/?data=x&url=https%3A%2F%2Fzoom.us%2Fj%2F1&url=https%3A%2F%2Fzoom.us%2Fj%2F2"),
            Found("unwrap: plus is a space", description:
                "https://nam12.safelinks.protection.outlook.com/?url=+https%3A%2F%2Fzoom.us%2Fj%2F1%3Fpwd%3Da+b+&data=x"),
            Found("unwrap: escaped plus stays a plus", description:
                "https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2Fzoom.us%2Fj%2F1%3Fpwd%3Da%2Bb"),
            Found("unwrap: invalid escape stays as written", description:
                "https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2Fzoom.us%2Fj%2F1%3Fpwd%3D%FF%C3%A9%e2%82"),
            Found("unwrap: inner address not a web link keeps the wrapper", description:
                "https://nam12.safelinks.protection.outlook.com/?url=javascript%3Aalert(1)"),
            Found("unwrap: Google redirect without www", description: "https://google.com/url?q=https%3A%2F%2Fzoom.us%2Fj%2F1"),
            Found("unwrap: Google redirect with an upper-case path is kept", description: "https://www.google.com/URL?q=https%3A%2F%2Fzoom.us%2Fj%2F1"),
            Found("unwrap: Google redirect with q later", description: "https://www.google.com/url?sa=D&q=https%3A%2F%2Fzoom.us%2Fj%2F1"),
            Found("unwrap: other Google host is kept", description: "https://maps.google.com/url?q=https%3A%2F%2Fzoom.us%2Fj%2F1"),
            Found("unwrap: one level only", description:
                "https://www.google.com/url?q=https%3A%2F%2Fnam12.safelinks.protection.outlook.com%2F%3Furl%3Dhttps%253A%252F%252Fzoom.us%252Fj%252F1"),
            Found("unwrap: empty q keeps the wrapper", description: "https://www.google.com/url?q=&sa=D"),
            Found("unwrap: url without a value", description: "https://nam12.safelinks.protection.outlook.com/?url&url=https%3A%2F%2Fzoom.us%2Fj%2F1"),
            Found("non-ascii host: safe links host with Kelvin signs", description:
                "https://nam12.safelin\u212As.protection.outloo\u212A.com/?url=https%3A%2F%2Fzoom.us%2Fj%2F1"),
        ]);

        // Each service's rule, on both sides of it.
        string[] services =
        [
            "https://meet.google.com/lookup/abc", "https://meet.google.com/lookup", "https://meet.google.com/abc-defg-hi",
            "https://meet.google.com/abc-defg-hijk", "https://meet.google.com/abc1-defg-hij", "https://meet.google.com/lookup/abc/",
            "https://zoom.us/j/1", "https://zoom.us/s/1", "https://zoom.us/w/1", "https://zoom.us/wc/1", "https://zoom.us/wc/join/1",
            "https://zoom.us/J/1", "https://zoom.us/jx/1", "https://us02web.zoom.us/my/jdoe", "https://notzoom.us/j/1",
            "https://zoom.us.example.com/j/1", "https://zoomgov.com/j/1", "https://acme.zoomgov.com/s/1", "https://zoom.us:8443/j/1",
            "https://zoom.us:443/j/1", "https://user@zoom.us/j/1", "https://teams.microsoft.com/l/meetup-join/x",
            "https://teams.microsoft.com/L/MEETUP-JOIN/x", "https://teams.microsoft.com/meet/1", "https://teams.microsoft.com/l/channel/x",
            "https://teams.live.com/meet/1", "https://teams.live.com/l/meetup-join/x", "https://webex.com/join/1",
            "https://acme.webex.com/wbxmjs/joinservice/x", "https://acme.webex.com/x/J.PHP", "https://acme.webex.com/webappng/sites/x",
            "https://app.slack.com/client/T012AB3C4", "https://slack.com/huddle/T012AB3C4", "https://acme.whereby.com/room/",
            "https://whereby.com/", "https://meet.goto.com/", "https://global.gotomeeting.com/install", "https://app.goto.com/meeting/1",
            "https://app.goto.com/x", "https://meet.jit.si/", "https://meet.jit.si/x//", "https://8x8.vc/x", "https://chime.aws/",
            "https://app.chime.aws/meetings/1", "https://meet.jit.si/x?y=1#z", "https://whereby.com/a%20b",
        ];
        cases.AddRange(services.Select(url => Found($"service: {url}", location: url)));
        return cases;
    }

    private static List<RecognizeCase> MeetingRecognizeCases()
    {
        var cases = new List<RecognizeCase>
        {
            Recognized("test: Meet_opens_as_the_given_account", "https://meet.google.com/abc-defg-hij?hs=122&authuser=0", everyEmail: true),
            Recognized("test: Other_services_ignore_the_account", "https://zoom.us/j/123?pwd=x"),
            Recognized("test: Non_web_links_are_never_opened (javascript)", "javascript:alert(1)"),
            Recognized("test: Non_web_links_are_never_opened (file)", "file:///C:/Windows/notepad.exe"),
            Recognized("bug: ForAccount throws for a Meet link with a password and no user name", "https://:pw@meet.google.com/abc-defg-hij",
                       everyEmail: true),
            Recognized("non-ascii host: Kelvin sign makes a Slack huddle", "https://app.slac\u212A.com/huddle/T012AB3C4/C012AB3C4"),
            Recognized("non-ascii host: dotted capital I is not i", "https://teams.m\u0130crosoft.com/meet/1"),
            Recognized("non-ascii host: fullwidth letters are not zoom", "https://ｚｏｏｍ.us/j/1"),
            Recognized("decided: IPv6 parser overrun", "https://[1:2:3:4:5:6:7:8:/64]/x"),
        };
        string[] urls =
        [
            "https://meet.google.com/abc-defg-hij", "https://meet.google.com/abc-defg-hij?", "https://meet.google.com/abc-defg-hij??hs=1",
            "https://meet.google.com/abc-defg-hij?&&hs=1&&", "https://meet.google.com/abc-defg-hij?AUTHUSER=2",
            "https://meet.google.com/abc-defg-hij?AuthUser=2&hs=1", "https://meet.google.com/abc-defg-hij?authuser",
            "https://meet.google.com/abc-defg-hij?authuser=1&authuser=2", "https://meet.google.com/abc-defg-hij?xauthuser=1",
            "https://meet.google.com/abc-defg-hij?hs=1#frag", "https://meet.google.com/abc-defg-hij#a b",
            "https://user:pw@meet.google.com/abc-defg-hij", "https://user@meet.google.com/abc-defg-hij",
            "https://user:@meet.google.com/abc-defg-hij", "https://:@meet.google.com/abc-defg-hij",
            "https://us%40er@meet.google.com/abc-defg-hij", "https://meet.google.com:8443/abc-defg-hij",
            "https://meet.google.com:443/abc-defg-hij", "http://meet.google.com/abc-defg-hij", "http://meet.google.com:80/abc-defg-hij",
            "HTTPS://MEET.GOOGLE.COM/ABC-DEFG-HIJ", "https://meet.google.com/lookup/abcdefghij?authuser=1",
            "https://meet.google.com/abc-defg-hij?pli=1&q=a%20b&r=%C5%82", "https://meet.google.com/abc-defg-hij?q=a b&r=ł",
            "https://meet.google.com/abc-defg-hij?q=%7e%41%e9", "https://meet.google.com/./x/../abc-defg-hij",
            "  https://meet.google.com/abc-defg-hij  ", "https://www.google.com/url?q=https%3A%2F%2Fmeet.google.com%2Fabc-defg-hij%3Fauthuser%3D1",
            "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0?context=%7b%7d", "https://example.com/x", "", "   ",
            "not a link", "mailto:standup@example.com", "ftp://zoom.us/j/1", "https://zoom.us:65536/j/1", "https://zoom.us/j/1 2",
        ];
        cases.AddRange(urls.Select(url => Recognized($"recognize: {url}", url)));
        cases.Add(Recognized("recognize: Jitsi room with non-ASCII letters", "https://meet.jit.si/Zespół_Ążęć…"));

        // The services' rules and the wrappers, which the find cases have in text, as bare addresses too.
        string[] fromText = ["test: Other_meeting_services", "service:", "unwrap:", "non-ascii host: safe links"];
        cases.AddRange(MeetingFindCases()
            .Where(c => fromText.Any(start => c.Name.StartsWith(start, StringComparison.Ordinal)))
            .Select(c => Recognized(c.Name, c.Description ?? c.Location!)));
        return cases;
    }

    private static List<AddressCase> MeetingAddressCases()
    {
        string[] ascii =
        [
            "https://meet.google.com/abc-defg-hij", "HTTPS://VIDEO.EXAMPLE.COM/ABC?X=Y#Z", "Http://Video.Example.Com/",
            "https://teams.microsoft.com/l/meetup-join/19%3ameeting_ZjQ1NmE4%40thread.v2/0?context=%7b%22Tid%22%3a%22a1b2%22%7d",
            "https://video.example.com/a b", "https://video.example.com/a%20b", "https://video.example.com/%41%42",
            "https://video.example.com/a%zz", "https://video.example.com/j/1%", "https://video.example.com/j/1%2",
            "https://video.example.com/J/%7E%2f", "https://video.example.com/j/1?%7e%2F", "https://video.example.com/%4A/1",
            "https://video.example.com/%6a/1", "https://video.example.com/x{y}|z^`", "https://video.example.com/x?q=a b&r=ł#f g",
            "https://video.example.com", "https://video.example.com?x", "https://video.example.com#x", "https://video.example.com/?",
            "https://video.example.com/#", "https://video.example.com/j/1?", "https://video.example.com/j/1#",
            "https://video.example.com/j/1\n2", "https://video.example.com/j/1\t2", "https://video.example.com/j/1\u0001",
            "https://video.example.com/\u0000", "https://video.example.com/\u0001\u007F", "https://video.example.com/j/1\uFEFF",
            "https://video.example.com/\uD83D\uDE00", "https://video.example.com/a;b:c@d!$&'()*+,=", "https://video.example.com/[x]",
            "https://video.example.com/a#b#c", "https://video.example.com/a?b?c", "https://video.example.com//a//b",
            "https://video.example.com?a=%41&b=%e9&c=%E2%82%AC&d=%zz&e=é&f=[]{}|\\^`\"<>",
            // Dot segments, escaped dots and backslashes.
            "https://video.example.com/a/../b/./c", "https://video.example.com/./", "https://video.example.com/../",
            "https://video.example.com/a/..", "https://video.example.com/a/b/..", "https://video.example.com/a/b/../../../c",
            "https://video.example.com/a/./b/.", "https://video.example.com/./a", "https://video.example.com/.a/..b/",
            "https://video.example.com/a/%2e%2e/b", "https://video.example.com/a/%2E/b", "https://video.example.com/a/%2e%2E/b",
            "https://video.example.com/a/.%2e/b", "https://video.example.com/a/%2e./b", "https://video.example.com/a/%2e%2e%2fb",
            "https://video.example.com/..%2fj/1", "https://video.example.com/%2e/j/1", "https://video.example.com/a/./../j/1",
            "https://video.example.com/x\\y", "https://video.example.com/a\\..\\b", "https://video.example.com/a/..\\b",
            "https://video.example.com/a\\.\\b\\", "https://video.example.com?x\\y", "https://video.example.com#x\\y",
            // Escaped UTF-8 in each part: valid, mixed case, truncated, invalid, overlong, surrogate, past U+10FFFF.
            "https://video.example.com/%E2%82%AC", "https://video.example.com/%e2%82%ac", "https://video.example.com/%C3%a9",
            "https://video.example.com/%c3", "https://video.example.com/%c3%28", "https://video.example.com/%e2%82",
            "https://video.example.com/%e2%82%ac%e2", "https://video.example.com/%e2%82%e2%82%ac", "https://video.example.com/%c0%af",
            "https://video.example.com/%ed%a0%80", "https://video.example.com/%f0%9f%98%80", "https://video.example.com/%f4%90%80%80",
            "https://video.example.com/%ef%bf%bf", "https://video.example.com/%ef%bb%bf", "https://video.example.com/%FF",
            "https://video.example.com/%e9", "https://video.example.com/%c2%80", "https://video.example.com/%ee%80%80",
            "https://video.example.com/?%e2%82%ac%c3%e9%ee%80%80%ef%bf%bf", "https://video.example.com/#%e2%82%ac%c3%e9%ee%80%80",
            "https://%e2%82%ac%c3%e9@video.example.com/",
            // The address's start and its authority.
            "https:/\\video.example.com/j/1", "https:\\/video.example.com/j/1", "https:\\\\video.example.com/j/1",
            "https:\\\\video.example.com\\j\\1", "https://video.example.com\\j/1", "https://video.example.com:443\\j",
            "https:///video.example.com/j/1", "https:////video.example.com/j/1", "http:/video.example.com/j/1",
            "https:video.example.com/j/1", "https ://video.example.com/", "https://", "https:///x", "\u0001https://video.example.com/",
            "\uFEFFhttps://video.example.com/", "javascript:alert(1)", "file:///C:/x.exe", "ftp://video.example.com/",
            "mailto:standup@example.com", "https://exa mple.com/", "https://exa_mple.com/", "https://-a.example/", "https://a-.example/",
            "https://a..b/", "https://.a/", "https://a./", "https://./", "https://VIDEO.example.COM./x",
            "https://" + new string('a', 64) + ".example/", "https://a%41.example/", "https://video.example.com\u0000/",
            "https://xn--a.example/", "https://4294967296/", "https://256.0.0.1/", "https://1.2.3.4.5/", "https://1.2.3.4./",
            "https://1.2.3.08/", "https://0x/", "https://1e2/",
            // Ports.
            "https://video.example.com:443/x", "https://video.example.com:8443/x", "http://video.example.com:80/x",
            "http://video.example.com:443/x", "https://video.example.com:80/x", "https://video.example.com:0/",
            "https://video.example.com:65535/", "https://video.example.com:65536/", "https://video.example.com:+1/",
            "https://video.example.com:0443/", "https://video.example.com:000000000443/", "https://video.example.com:44a/",
            "https://video.example.com::443/", "https://video.example.com:/x", "https://video.example.com:",
            "http://video.example.com:80:80/", "https://video.example.com:443",
            // User info.
            "https://user:pw@video.example.com/x?y#z", "https://@video.example.com/j/1", "https://a@b@video.example.com/j/1",
            "https://us er@video.example.com/", "https://ü@video.example.com/", "https://a:b:c@video.example.com/",
            "https://:pw@video.example.com/", "https://us%40er@video.example.com/", "https://a\\b@video.example.com/",
            "https://a#b@video.example.com/", "https://a/b@video.example.com/", "https://a?b@video.example.com/",
            "https://a@", "https://video.example.com/x@", "https://a@video.example.com@",
            // A "%" that doesn't start an escape, and the escapes after it.
            "https://zoom.us/%/%2e%2e/j/1", "https://video.example.com/%/../x", "https://video.example.com/a%2e%/x", "https://video.example.com/%%41",
            "https://video.example.com/%4%41", "https://video.example.com/%x%2e%2e/", "https://video.example.com/%%c3%a9", "https://video.example.com/?%%41",
            "https://meet.google.com/abc-defg-hij?x=%%41", "https://video.example.com/#%%41", "https://%%41@video.example.com/",
            "https://video.example.com/Team%4\U0001F389", "https://video.example.com/%\U0001F389x", "https://video.example.com/%4\U0001F389?%4\U0001F389#%4\U0001F389",
            "https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2Fmeet.jit.si%2FTeam%4\U0001F389",
            // What switches on .NET's IRI mode, seen through the fragment's trailing white space.
            "https://meet.google.com/abc-defg-hij#x%C3%A9%20", "https://video.example.com/a#x%20", "https://video.example.com/a#x%C3%A9%20%20",
            "https://video.example.com/a#x%C3%A9%09%0A%0D%20", "https://video.example.com/a#x%C3%A9%0B", "https://video.example.com/a#x%C3%A9%20y",
            "https://video.example.com/é#x%20", "https://video.example.com/?é#x%20", "https://video.example.com/%80#x%20",
            "https://video.example.com/%E2%82#x%20", "https://video.example.com/a%2Fb#x%20", "https://video.example.com/a%41#x%20",
            "https://video.example.com/a%zz#x%20", "https://video.example.com/a%z#x%20", "https://video.example.com/a%3A#x%20",
            "https://video.example.com/#x%20%", "https://video.example.com/#x%20%2", "https://us%41er@video.example.com/#x%20",
            "https://video.example.com/é#x\n%20", "https://video.example.com/é#x\u000b%20", "https://video.example.com/é#x%20#y%20",
            "https://video.example.com/é#%20", "https://video.example.com/é%20", "https://video.example.com/?qé%20",
        ];
        string[] ip =
        [
            "https://127.1/x", "https://0x7f.0.0.1/x", "https://0127.0.0.1/", "https://4294967295/", "https://1.2.3/", "https://0.0.0.0/",
            "https://1.2.3.04/", "https://0x.1.2.3/", "https://1.0x100.3/", "https://1.65535/", "https://1.65536/", "https://1.16777215/",
            "https://1.16777216/", "https://01.02.03.04/", "https://1.2.3.4:80/", "https://0xffffffff/", "https://0X7F.1/",
            "https://[::1]/x", "https://[0:0:0:0:0:0:0:1]/", "https://[2001:DB8::1]/", "https://[::ffff:127.0.0.1]/",
            "https://[fe80::1%25eth0]/", "https://[fe80::1%eth0]/", "https://[fe80::1%25]/", "https://[::1/", "https://[zz]/",
            "https://[::]/", "https://[0::]/", "https://[1:0:0:2:0:0:0:3]/", "https://[1:0:2:3:4:5:6:7]/", "https://[1::2:3:4:5:6:7]/",
            "https://[::1.2.3.4]/", "https://[::FFFF:1.2.3.4]/", "https://[::ffff:0102:0304]/", "https://[0001:0002::00a]/",
            "https://[1:2:3:4:5:6:7:8:9]/", "https://[::1]:8080/", "https://[::1]x/", "https://[::1]x", "https://::1/",
            "https://[v1.x]/", "https://user@[::1]:99/", "https://[1:2:3:4:5:6:7::]/", "https://[::2:3:4:5:6:7:8]/",
            "https://[0:0:1:0:0:1:0:0]/", "https://[1:0:0:0:1:0:0:0]/", "https://[::ffff:0:1.2.3.4]/", "https://[1:2:3:4:0:5efe:1.2.3.4]/",
            "https://[::0:1.2.3.4]/", "https://[::1:2]/", "https://[1::]/", "https://[:1]/", "https://[1:::2]/", "https://[12345::]/",
            "https://[::1.2.3]/", "https://[::1.2.3.256]/", "https://[1:2:3:4:5:6:7:8]/", "https://[1:2:3:4:5:6:1.2.3.4]/",
            "https://[::1]:/", "https://[::1]:65536/", "https://[::1]:0x50/", "https://[::1]?x", "https://[::1]#x",
            "https://[::ABCD:ef01]/", "https://[0:0:0:0:0:ffff:0:0]/", "https://[::5efe:1.2.3.4]/",
            // Zones holding delimiters, prefixes, and what may follow the "]".
            "https://[fe80::1%25eth0?x]/r/1", "https://[fe80::1%25eth0#x]/r/1", "https://[fe80::1%25eth0:x]/r/1", "https://[fe80::1%25eth0\\x]/r/1",
            "https://[fe80::1%25eth0 x]/r/1", "https://[fe80::1%25eth0é]/r/1", "https://[fe80::1%]/r/1", "https://[fe80::1%25eth0@x]/r/1",
            "https://user@[fe80::1%25a@b]/r/1", "https://[fe80::1%25a]x/r/1", "https://[fe80::1%eth0/64]/x", "https://[fe80::1/64%eth0]/x",
            "https://[::1/0]/x", "https://[::1/64]/r/1", "https://[::1/99]/x", "https://[::1/100]/x", "https://[::1/128]/x", "https://[::1/]/x",
            "https://[::1/6a]/x", "https://[/64]/x", "https://[::/64]/x", "https://[1:2:3:4:5:6:7:8/64]/x", "https://[1:2:3:4:5:6:7/64]/x",
            "https://[::1/64/64]/x", "https://[ffff:0:FFFF:FFFF::1:ffff:/64]/r/1", "https://[5efe::0000:/99]", "https://[::1:2:3:4:5:6:/64]/x",
            "https://[::1]\\x", "https://[::1]x\\y", "https://[::1]:443\\x",
            "https://[::01.2.3.4]/r/1", "https://[::1.02.3.4]/r/1", "https://[::1.2.3.04]/r/1", "https://[::0.2.3.4]/r/1", "https://[::00.2.3.4]/r/1",
            "https://[::1.2.3.4%25z]/r/1", "https://[::1.2.3.4/64]/r/1", "https://[1:2:3:4:5:6:7:8::]/x", "https://[::1:2:3:4:5:6:7:8]/x",
        ];
        string[] nonAscii =
        [
            "https://BÜCHER.example/x", "https://bücher.example/x", "https://teams.m\u0130crosoft.com/meet/1",
            "https://app.slac\u212A.com/huddle/x", "https://a\u2603b.example/", "https://a\u200Db.example/", "https://ex\u00ADample.com/",
            "https://\uD83D\uDE00.example/", "https://a\u3002b/", "https://a\uFF0Eb/", "https://a\u3002\u3002b/", "https://\u00FF.example/",
            "https://ｚｏｏｍ.us/j/1", "https://Ｚｏｏｍ.us/j/1", "https://Zｏｏｍ.us/j/1", "https://e\u0301.example/",
            "https://A\u030A.example/", "https://\u212B.example/", "https://\u2126.example/", "https://\u1100\u1161.example/",
            "https://\uF900.example/", "https://\uD87E\uDC00.example/", "https://X\u0301.example/", "https://K\u0301.example/",
            "https://a\u200Eb.example/", "https://a\u200Fb.example/", "https://a\u202Ab.example/", "https://a\u202Eb.example/",
            "https://a\u2066b.example/", "https://a\u061Cb.example/", "https://\u200E.example/", "https://a\u0080b.example/",
            "https://a\uFFFEb.example/", "https://a\uFFFFb.example/", "https://a\u3000b.example/", "https://a\u00A0b.example/",
            "https://A\u0130.example/", "https://\u0391\u0392\u0393.example/", "https://A\u0391\u0392\u0393.example/",
            "https://a\u037Eb.example/", "https://a\u1FEFb.example/", "https://\uFB01.example/", "https://Ka\u0301.example/",
            "https://\uD834\uDD5E.example/", "https://vid\u00E9o.example:8443/r/1?q=1#f", "https://user@BÜCHER.example/x",
            // Normalisation around what .NET's normaliser doesn't know: Unicode 16 compositions, and marks added since.
            "https://a\U0001611E\U0001611Fb.example/", "https://a\U00016123b.example/", "https://a\U0001611E\U0001611E\U0001611Fb.example/",
            "https://a\U000105D2\u0307b.example/", "https://a\U000105C9b.example/", "https://a\U000113C2\U000113C2b.example/",
            "https://a\U00016D63\U00016D67b.example/", "https://e\u0301\u1AD0.example/", "https://e\u1AD0\u0301.example/",
            "https://a\u0316\u1AE5\u0301b.example/", "https://a\u0897\u0301b.example/", "https://a\u0301\u05C8b.example/",
            "https://-\U0001611E\U0001611Fb.example/", "https://A\U0001611E\U0001611Fb.example/",
            // A rebuilt host .NET can't read again.
            "https://\u200E/x", "https://a\u037Eb.example/x",
        ];
        // Which hosts .NET takes as a DNS name, which as a UNC name, and which not at all, at the edges of each rule.
        var hostRules = new List<string>
        {
            "x.y.-z.zoom.us", "1.-2", "-\U00002603.example", "_.\U0000212A", "-\U0000F900B.example", "_.-b", "_.a.-b", "_._b", "_.a._b", "a_.b",
            "_..a", "_.", "_.a.", "123._a", "1-.x", "-1", "-", "_", "-a.\U00003002b", "_a\U00000301", "_\U00010400", "-\U00002160.example",
            "localhost", "LocalHost", "loopback", "LOOPBACK", "LOOPBAC\U0000212A", "loopback.", "_loopback", "-LOCALHOST", "l\U000000F6calhost",
            "loopback:8443", "user@loopback", "\U000000E9.example", "\U000000E9\U00002603",
        };
        foreach (int n in new[] { 62, 63, 64 })
        {
            hostRules.Add(new string('a', n) + ".example");
            hostRules.Add(new string('1', n) + ".example");
            hostRules.Add(new string('\u00E9', n - 4) + ".example");
            hostRules.Add(string.Concat(Enumerable.Repeat("\u0142", (n - 4) / 2)) + (n % 2 == 1 ? "a" : "") + ".example");
        }

        foreach (int n in new[] { 14, 15 })
        {
            hostRules.Add(string.Concat(Enumerable.Repeat("\U0001F600", n)) + ".example");
        }

        foreach (int n in new[] { 255, 256, 257 })
        {
            hostRules.Add("_" + new string('a', n - 1));
            hostRules.Add("-" + new string('\u00E9', n - 1));
        }

        return
        [
            .. ascii.Select(uri => Address("ascii host", uri)),
            .. ip.Select(uri => Address("ip host", uri)),
            .. nonAscii.Select(uri => Address("non-ascii host", uri)),
            .. hostRules.Select(host => Address("host rules", $"https://{host}/x")),
        ];
    }

    private static List<object> MeetingCharacterRows()
    {
        var rows = new List<object>(Enum.GetValues<MeetingProvider>().Select(provider =>
        {
            var link = new MeetingLink(provider, new Uri("https://video.example.com/"));
            return new ProviderRow(provider.ToString(), link.ProviderName, link.JoinLabel);
        }));
        for (int ascii = 0; ascii < 0x80; ascii++)
        {
            string c = ((char)ascii).ToString();
            rows.Add(new AsciiRow(
                ascii, AddressOutcome($"https://a{c}b.example/"), AddressOutcome($"https://video.example.com/a{c}b"),
                AddressOutcome($"https://video.example.com/?a{c}b"), AddressOutcome($"https://video.example.com/#a{c}b"),
                AddressOutcome($"https://a{c}b@video.example.com/"), TextOutcome($"Join https://meet.jit.si/a{c}b now")));
        }

        for (int value = 0; value < 0x100; value++)
        {
            string upper = "%" + value.ToString("X2"), lower = upper.ToLowerInvariant();
            foreach (string escape in value < 0x80 && lower != upper ? [upper, lower] : new[] { upper })
            {
                var row = EscapeRowOf(escape);
                if (row != new EscapeRow(escape, $"/a{escape}b", $"?a{escape}b", $"#a{escape}b", $"a{escape}b"))
                {
                    rows.Add(row);
                }
            }
        }

        rows.AddRange(SweepRows());
        rows.AddRange(EntityRows());
        rows.AddRange(HostRunRows());
        rows.AddRange(CodePointRows());
        rows.AddRange(PercentRows());
        return rows;
    }

    /// <summary>Every host up to four characters from the alphabet 1 a - _ . é ☃.</summary>
    private static IEnumerable<HostRunRow> HostRunRows()
    {
        const string alphabet = "1a-_.\u00E9\u2603";
        for (int length = 1; length <= 4; length++)
        {
            var outcomes = new StringBuilder();
            var hosts = new SortedDictionary<string, string>(StringComparer.Ordinal);
            int count = (int)Math.Pow(alphabet.Length, length);
            for (int index = 0; index < count; index++)
            {
                var host = new StringBuilder();
                for (int place = length - 1, rest = index; place >= 0; place--)
                {
                    host.Insert(0, alphabet[rest % alphabet.Length]);
                    rest /= alphabet.Length;
                }

                string text = host.ToString();
                string? got = LinkIn($"https://{text}/x")?.Uri.Host;
                outcomes.Append(got is null ? '-' : got == text ? '=' : '*');
                if (got is not null && got != text)
                {
                    hosts[text] = got;
                }
            }

            yield return new HostRunRow(alphabet, length, outcomes.ToString(), hosts.Count == 0 ? null : hosts);
        }
    }

    /// <summary>
    /// Code point sweeps, each as runs of hex "first-last": "dash host rejected", the code points c for which Uri rejects
    /// https://-c.example/ (a UNC name, which takes only letters), where it otherwise gives the host as written; and
    /// .NET's normaliser, the code points it decomposes ("dotnet nfd decomposes") and the combining classes it knows,
    /// as the code points its NFD moves before U+0301 ("dotnet nfd moves before U+0301", classes 1 to 229) or after
    /// U+0316 ("dotnet nfd moves after U+0316", classes above 220).
    /// </summary>
    private static IEnumerable<CodePointsRow> CodePointRows()
    {
        var rejected = new List<int>();
        var decomposes = new List<int>();
        var before = new List<int>();
        var after = new List<int>();
        for (int codePoint = 0x80; codePoint <= 0x10FFFF; codePoint++)
        {
            if (codePoint is >= 0xD800 and <= 0xDFFF)
            {
                continue;
            }

            string c = char.ConvertFromUtf32(codePoint);
            string? host = LinkIn($"https://-{c}.example/")?.Uri.Host;
            if (host is null)
            {
                rejected.Add(codePoint);
            }
            else if (host != $"-{c}.example")
            {
                throw new InvalidOperationException($"U+{codePoint:X4} in a UNC host changed: {host}");
            }

            // .NET's normaliser throws on U+FFFE.
            if (codePoint == 0xFFFE)
            {
                continue;
            }

            if (c.Normalize(NormalizationForm.FormD) != c)
            {
                decomposes.Add(codePoint);
            }

            if (("\u0301" + c).Normalize(NormalizationForm.FormD) != "\u0301" + c)
            {
                before.Add(codePoint);
            }

            if ((c + "\u0316").Normalize(NormalizationForm.FormD) != c + "\u0316")
            {
                after.Add(codePoint);
            }
        }

        // The ASCII ones too, which the sweep above starts after.
        for (int codePoint = 0; codePoint < 0x80; codePoint++)
        {
            string c = ((char)codePoint).ToString();
            if (("\u0301" + c).Normalize(NormalizationForm.FormD) != "\u0301" + c || (c + "\u0316").Normalize(NormalizationForm.FormD) != c + "\u0316")
            {
                throw new InvalidOperationException($"U+{codePoint:X4} has a combining class");
            }
        }

        yield return new CodePointsRow("dash host rejected", Runs(rejected));
        yield return new CodePointsRow("dotnet nfd decomposes", Runs(decomposes));
        yield return new CodePointsRow("dotnet nfd moves before U+0301", Runs(before));
        yield return new CodePointsRow("dotnet nfd moves after U+0316", Runs(after));
    }

    private static string Runs(List<int> codePoints)
    {
        var runs = new List<string>();
        for (int at = 0; at < codePoints.Count;)
        {
            int end = at;
            while (end + 1 < codePoints.Count && codePoints[end + 1] == codePoints[end] + 1)
            {
                end++;
            }

            runs.Add(end == at ? $"{codePoints[at]:X}" : $"{codePoints[at]:X}-{codePoints[end]:X}");
            at = end + 1;
        }

        return string.Join(" ", runs);
    }

    /// <summary>"%" followed by two of: %, 4, e, x, ., /, é, an emoji (two UTF-16 units), %41, %c3%a9, %2e and a space.</summary>
    private static IEnumerable<PercentRow> PercentRows()
    {
        string[] units = ["%", "4", "e", "x", ".", "/", "\u00E9", "\U0001F389", "%41", "%c3%a9", "%2e", " "];
        foreach (string first in units)
        {
            foreach (string second in units)
            {
                string body = "%" + first + second;
                yield return new PercentRow(
                    body, LinkIn($"https://video.example.com/a{body}b")?.Uri.AbsolutePath, LinkIn($"https://video.example.com/?a{body}b")?.Uri.Query,
                    LinkIn($"https://video.example.com/#a{body}b")?.Uri.Fragment, LinkIn($"https://a{body}b@video.example.com/")?.Uri.UserInfo);
            }
        }
    }

    private static EscapeRow EscapeRowOf(string escape) => new(
        escape, LinkIn($"https://video.example.com/a{escape}b")?.Uri.AbsolutePath, LinkIn($"https://video.example.com/?a{escape}b")?.Uri.Query,
        LinkIn($"https://video.example.com/#a{escape}b")?.Uri.Fragment, LinkIn($"https://a{escape}b@video.example.com/")?.Uri.UserInfo);

    /// <summary>
    /// Every code point from U+0080 up, in five places, listing the runs that break each sweep's rule:
    /// "host": in https://a?b.example/, the host is "a?b.example" put in Unicode normalisation form C (as it is where
    /// .NET won't normalise it), or "rejected";
    /// "description": in "Join https://meet.jit.si/a?b now", the link is that address with the path escaped as UTF-8;
    /// "escaped path", "escaped query", "escaped fragment", "escaped user info": the code point's UTF-8, escaped in
    /// lower-case hex, comes back in upper case ("upper"), or as written ("typed").
    /// </summary>
    private static IEnumerable<SweepRow> SweepRows()
    {
        var host = new SweepRuns("host");
        var description = new SweepRuns("description");
        SweepRuns[] escaped = [new("escaped path"), new("escaped query"), new("escaped fragment"), new("escaped user info")];
        for (int codePoint = 0x80; codePoint <= 0x10FFFF; codePoint++)
        {
            if (codePoint is >= 0xD800 and <= 0xDFFF)
            {
                continue;
            }

            string c = char.ConvertFromUtf32(codePoint);
            string pct = Escaped(c, "X2");

            var hostLink = LinkIn($"https://a{c}b.example/");
            if (hostLink is not null && AddressOutcome(hostLink) != $"|{hostLink.Uri.Host}|443|/||")
            {
                throw new InvalidOperationException($"U+{codePoint:X4} in a host changed more than the host: {AddressOutcome(hostLink)}");
            }

            host.Add(codePoint, hostLink?.Uri.Host ?? "rejected", Composed($"a{c}b.example"));
            description.Add(codePoint, TextOutcome($"Join https://meet.jit.si/a{c}b now") ?? "none", $"Jitsi|https://meet.jit.si/a{c}b|/a{pct}b");

            // Typed as it is, a code point always comes back escaped as UTF-8 in upper case.
            var raw = LinkIn($"https://a{c}b@video.example.com/a{c}b?a{c}b#a{c}b")
                      ?? throw new InvalidOperationException($"U+{codePoint:X4} in the path, query, fragment or user info was rejected");
            if ((raw.Uri.UserInfo, raw.Uri.AbsolutePath, raw.Uri.Query, raw.Uri.Fragment) != ($"a{pct}b", $"/a{pct}b", $"?a{pct}b", $"#a{pct}b"))
            {
                throw new InvalidOperationException($"U+{codePoint:X4} typed into an address isn't escaped as UTF-8: {AddressOutcome(raw)}");
            }

            // Each part with its leading "/", "?" or "#", as Uri gives it.
            string lower = Escaped(c, "x2");
            (string? Part, string Mark)[] parts =
            [
                (LinkIn($"https://video.example.com/a{lower}b")?.Uri.AbsolutePath, "/"),
                (LinkIn($"https://video.example.com/?a{lower}b")?.Uri.Query, "?"),
                (LinkIn($"https://video.example.com/#a{lower}b")?.Uri.Fragment, "#"),
                (LinkIn($"https://a{lower}b@video.example.com/")?.Uri.UserInfo, ""),
            ];
            for (int i = 0; i < escaped.Length; i++)
            {
                var (part, mark) = parts[i];
                string outcome = part == $"{mark}a{pct}b" ? "upper" : part == $"{mark}a{lower}b" ? "typed" : part ?? "rejected";
                escaped[i].Add(codePoint, outcome, "upper");
            }

            CheckSchemeLetters(c);
        }

        return [.. host.Rows, .. description.Rows, .. escaped.SelectMany(s => s.Rows)];
    }

    /// <summary>The Rust pattern spells each letter of "https" as its ASCII pair; .NET's IgnoreCase must agree.</summary>
    private static void CheckSchemeLetters(string c)
    {
        for (int at = 0; at < "https".Length; at++)
        {
            string scheme = "https"[..at] + c + "https"[(at + 1)..];
            bool asciiPair = c.Length == 1 && char.ToLowerInvariant(c[0]) == "https"[at] && c[0] < 0x80;
            // When the regex takes the odd scheme, the whole text is one address it then rejects; otherwise it finds the
            // meet.jit.si address inside.
            bool taken = TextOutcome($"{scheme}://x.example/https://meet.jit.si/a") is null;
            if (taken != asciiPair)
            {
                throw new InvalidOperationException($"{scheme} is {(taken ? "" : "not ")}taken as a web address");
            }
        }
    }

    private static IEnumerable<EntityRow> EntityRows()
    {
        // .NET's own entity table (System.Net.WebUtility+HtmlEntities), keyed by the name's characters packed into a ulong.
        var table = typeof(WebUtility).GetNestedType("HtmlEntities", BindingFlags.NonPublic)
                        ?.GetField("s_lookupTable", BindingFlags.NonPublic | BindingFlags.Static)?.GetValue(null) as IDictionary
                    ?? throw new InvalidOperationException("WebUtility's entity table has moved: read the new .NET source and update this");
        var names = new List<string>();
        foreach (DictionaryEntry entry in table)
        {
            ulong key = (ulong)entry.Key;
            var name = new StringBuilder();
            for (; key != 0; key >>= 8)
            {
                name.Insert(0, (char)(key & 0xFF));
            }

            names.Add(name.ToString());
        }

        string[] others =
        [
            "&AMP;", "&Amp;", "&nbsp", "&NewLine;", "&hellip", "&;", "&&amp;", "&a&amp;", "&amp", "&ampx;", "&verylongname;", "&ﬁ;",
            "&\u0100;", "&\u00E9;", "&#65;", "&#x41;", "&#X41;", "&# 65;", "&#65 ;", "&#\t65\n;", "&#+65;", "&#-0;", "&#-1;", "&#0;",
            "&#00000000065;", "&#x0041;", "&#x 41;", "&#x+41;", "&#65\u0000;", "&#65\u0000\u0000;", "&#65 \u0000;", "&#65\u0000 ;",
            "&#x41\u0000;", "&#xD800;", "&#xDFFF;", "&#55296;", "&#xD7FF;", "&#xE000;", "&#xFFFF;", "&#x10FFFF;", "&#x110000;",
            "&#4294967295;", "&#4294967296;", "&#;", "&#x;", "&#X;", "&#xg;", "&#1e2;", "&#٣;", "&#x1F600;", "&#128512;", "&#38;",
            "&#38;amp;", "&amp;amp;", "&#x2F;", "&#47;", "&#32;", "&#160;", "&#x200B;", "&#12288;", "&#x3C;", "&#62;", "&#34;",
            "&#39;", "&#46;", "&#x29;", "&#0000000000000000000000000065;", "&#x00000000041;", "&#+-65;", "&#++65;", "&#65+;",
            "&#\u00A065;", "&#\u200365;",
        ];
        return
        [
            .. names.Order(StringComparer.Ordinal).Select(name => $"&{name};").Concat(others)
                .Select(text => new EntityRow(text, TextOutcome($"Join https://meet.jit.si/a{text}b now"))),
        ];
    }

    private sealed class SweepRuns(string sweep)
    {
        public List<SweepRow> Rows { get; } = [];

        public void Add(int codePoint, string outcome, string rule)
        {
            if (outcome == rule)
            {
                return;
            }

            if (Rows.Count > 0 && Rows[^1] is { } last && last.Last == codePoint - 1 && last.Outcome == outcome)
            {
                Rows[^1] = last with { Last = codePoint };
            }
            else
            {
                Rows.Add(new SweepRow(sweep, codePoint, codePoint, outcome));
            }
        }
    }

    private static FindCase Found(
        string name, string? location = null, string? description = null, string? hangout = null, ConferenceCase? conference = null)
    {
        var info = conference is null
            ? null
            : new ConferenceInfo(conference.SolutionName, conference.EntryPoints.Select(p => new ConferenceEntryPoint(p.Type, p.Uri, null)).ToList());
        try
        {
            var link = MeetingLinkDetector.Find(MeetingEvent(location, description, hangout, info));
            return new FindCase(name, location, description, hangout, conference, LinkCaseOf(link), null);
        }
        catch (IndexOutOfRangeException e)
        {
            return new FindCase(name, location, description, hangout, conference, null, e.GetType().Name);
        }
    }

    private static RecognizeCase Recognized(string name, string url, bool everyEmail = false)
    {
        MeetingLink? link;
        try
        {
            link = MeetingLinkDetector.Recognize(url);
        }
        catch (IndexOutOfRangeException e)
        {
            return new RecognizeCase(name, url, null, null, e.GetType().Name);
        }

        return new RecognizeCase(
            name, url, LinkCaseOf(link),
            link is not null && everyEmail
                ? Emails.Select(email =>
                {
                    var (uri, error) = Opened(link, email);
                    return new AccountCase(email, uri, error);
                }).ToList()
                : null,
            null);
    }

    private static AddressCase Address(string group, string uri)
    {
        var meeting = MeetingLinkDetector.Find(MeetingEvent(
            null, null, null, new ConferenceInfo("Team Meeting", [new ConferenceEntryPoint("video", uri, null)])));
        var (rebuilt, error) = meeting is null ? (null, null) : Opened(meeting, Someone);
        return new(group, uri, LinkCaseOf(LinkIn(uri)), rebuilt == meeting?.Uri.OriginalString ? null : rebuilt, error);
    }

    private static ConferenceCase Conf(string? solution, params (string Type, string Uri)[] entryPoints) =>
        new(solution, entryPoints.Select(p => new EntryPointCase(p.Type, p.Uri)).ToList());

    private static CalendarEvent MeetingEvent(string? location, string? description, string? hangout, ConferenceInfo? conference) => new()
    {
        Key = new EventKey("google:corpus", "primary", "meeting"),
        Start = EventTime.At(At("2026-11-06T10:00:00+01:00")),
        End = EventTime.At(At("2026-11-06T11:00:00+01:00")),
        Location = location,
        Description = description,
        HangoutLink = hangout,
        Conference = conference,
    };

    /// <summary>The link Find gives for <paramref name="uri"/> as the only video entry point, with no solution name.</summary>
    private static MeetingLink? LinkIn(string uri) =>
        MeetingLinkDetector.Find(MeetingEvent(null, null, null, new ConferenceInfo(null, [new ConferenceEntryPoint("video", uri, null)])));

    /// <summary>An address's parts as "user info|host|port|path|query|fragment", or null when it isn't a link.</summary>
    private static string? AddressOutcome(string uri) => LinkIn(uri) is { } link ? AddressOutcome(link) : null;

    private static string AddressOutcome(MeetingLink link) =>
        $"{link.Uri.UserInfo}|{link.Uri.Host}|{link.Uri.Port}|{link.Uri.AbsolutePath}|{link.Uri.Query}|{link.Uri.Fragment}";

    /// <summary>The link in a description as "provider|address|path", or null when there is none.</summary>
    private static string? TextOutcome(string description) =>
        MeetingLinkDetector.Find(MeetingEvent(null, description, null, null)) is { } link
            ? $"{link.Provider}|{link.Uri.OriginalString}|{link.Uri.AbsolutePath}"
            : null;

    private static string Escaped(string text, string hex) => string.Concat(Encoding.UTF8.GetBytes(text).Select(b => "%" + b.ToString(hex)));

    private static LinkCase? LinkCaseOf(MeetingLink? link)
    {
        if (link is null)
        {
            return null;
        }

        var (forAccount, error) = Opened(link, Someone);
        var uri = link.Uri;
        return new LinkCase(
            link.Provider.ToString(), uri.OriginalString, uri.Scheme, Empty(uri.UserInfo), uri.Host, uri.Port, uri.AbsolutePath,
            Empty(uri.Query), Empty(uri.Fragment), link.DisplayText, forAccount == uri.OriginalString ? null : forAccount, error);
    }

    /// <summary>What ForAccount opens: the address Windows is handed, or the message of the exception it throws.</summary>
    private static (string? Uri, string? Error) Opened(MeetingLink link, string? email)
    {
        try
        {
            return (link.ForAccount(email).OriginalString, null);
        }
        catch (UriFormatException e)
        {
            return (null, e.Message);
        }
    }

    private static string? Empty(string value) => value.Length == 0 ? null : value;

    /// <summary>Normalisation form C, or the text as it is where .NET won't normalise it (noncharacters).</summary>
    private static string Composed(string text)
    {
        try
        {
            return text.Normalize(NormalizationForm.FormC);
        }
        catch (ArgumentException)
        {
            return text;
        }
    }
}
