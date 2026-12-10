// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using System.Net;
using System.Net.Sockets;
using System.Reflection;
using System.Runtime.ExceptionServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Dayflower.Core.Editing;
using Dayflower.Core.Model;
using Dayflower.Core.Providers;
using Dayflower.Providers.Google;
using Dayflower.Providers.Google.Api;
using Dayflower.Providers.Google.OAuth;
using Microsoft.Extensions.Logging.Abstractions;

/// <summary>
/// Golden files for the Google provider (step 4 of the port): what the mappers make of event and calendar payloads,
/// the bodies the writer builds, every HTTP exchange of a connection and of the OAuth client against scripted
/// answers, and sign-in through the real loopback receiver. The few random parts (the state, the PKCE verifier, Meet
/// request IDs, retry jitter, the loopback port) are checked here and recorded as placeholders.
/// </summary>
internal static partial class Corpus
{
    private const string GAccount = "google:1";
    private const string GCalendar = "me@example.com";
    private const string GWarsaw = "Europe/Warsaw";
    private const string GToken = """{"access_token":"access-1","expires_in":3599,"token_type":"Bearer"}""";

    /// <summary>A weekly half-hour meeting on Thursdays at 9:00 Warsaw time, ten times from 5 November 2026.</summary>
    private const string GSeries = """
        {"kind":"calendar#event","etag":"\"1\"","id":"series","status":"confirmed","htmlLink":"https://www.google.com/calendar/event?eid=x",
         "summary":"Weekly sync","iCalUID":"series@google.com","sequence":0,
         "creator":{"email":"me@example.com","self":true},"organizer":{"email":"me@example.com","self":true},
         "start":{"dateTime":"2026-11-05T09:00:00+01:00","timeZone":"Europe/Warsaw"},
         "end":{"dateTime":"2026-11-05T09:30:00+01:00","timeZone":"Europe/Warsaw"},
         "recurrence":["RRULE:FREQ=WEEKLY;COUNT=10"],
         "attendees":[{"email":"me@example.com","self":true,"organizer":true,"responseStatus":"accepted"},
                      {"email":"anna@example.com","responseStatus":"accepted"}],
         "reminders":{"useDefault":true}}
        """;

    private const string GOneOff = """
        {"id":"lunch","status":"confirmed","summary":"Lunch","organizer":{"email":"me@example.com","self":true},
         "start":{"dateTime":"2026-11-10T12:00:00+01:00","timeZone":"Europe/Warsaw"},
         "end":{"dateTime":"2026-11-10T13:00:00+01:00","timeZone":"Europe/Warsaw"},
         "attendees":[{"email":"me@example.com","self":true,"organizer":true,"responseStatus":"accepted"},
                      {"email":"anna@example.com","responseStatus":"accepted","comment":"Yum"},
                      {"email":"bob@example.com","responseStatus":"declined"},
                      {"email":"room@resource.calendar.google.com","resource":true,"responseStatus":"accepted"}]}
        """;

    /// <summary>The series' third occurrence, moved from 9:00 to 14:00.</summary>
    private const string GMoved = """
        {"id":"series_20261119T080000Z","status":"confirmed","recurringEventId":"series",
         "originalStartTime":{"dateTime":"2026-11-19T09:00:00+01:00","timeZone":"Europe/Warsaw"},
         "start":{"dateTime":"2026-11-19T14:00:00+01:00","timeZone":"Europe/Warsaw"},
         "end":{"dateTime":"2026-11-19T14:30:00+01:00","timeZone":"Europe/Warsaw"}}
        """;

    private const string GAllDaySeries = """
        {"id":"birthday","start":{"date":"2026-03-14"},"end":{"date":"2026-03-15"},"recurrence":["RRULE:FREQ=YEARLY"]}
        """;

    private static readonly Assembly GoogleAssembly = typeof(GoogleCalendarProvider).Assembly;

    private static readonly GoogleCalendarProvider GoogleParser =
        new(null, new HttpClient(), _ => Task.CompletedTask, TimeProvider.System, NullLoggerFactory.Instance);

    private static void RecordGoogle(string folder)
    {
        // The Google tests' recorded answers, found from the tool's own folder up to the repository's root.
        var root = new DirectoryInfo(AppContext.BaseDirectory);
        while (!File.Exists(Path.Combine(root.FullName, "Dayflower.slnx")))
        {
            root = root.Parent ?? throw new DirectoryNotFoundException("The repository root isn't above the tool.");
        }

        string fixtures = Path.Combine(root.FullName, "tests", "Dayflower.Providers.Google.Tests", "Fixtures");
        Write(folder, "google-events", GoogleEvents(fixtures));
        Write(folder, "google-writes", GoogleWrites());
        Write(folder, "google-http", GoogleExchanges(fixtures));
        Write(folder, "google-oauth", GoogleOAuth());
        Write(folder, "google-proxy", GoogleProxies());
    }

    // ---- The proxy .NET takes from environment variables ---------------------------------------------------------

    private static readonly string[] GProxyVariables = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "GATEWAY_INTERFACE"];

    private static readonly string[] GProxyProbes =
    [
        "https://www.googleapis.com/calendar/v3/x", "https://oauth2.googleapis.com/token", "http://www.googleapis.com/x",
        "https://example.com/", "https://www.example.com:8443/", "https://badexample.com/", "https://example.org/",
        "https://www.EXAMPLE.org/", "https://127.0.0.1/", "https://localhost/",
    ];

    /// <summary>
    /// Where the C# app's HttpClient sends each probe address for a set of proxy variables: .NET's own reading
    /// (<c>HttpEnvironmentProxy.TryCreate</c>, which <c>HttpClient.DefaultProxy</c> uses on Windows before Windows'
    /// settings), with the credentials it would give the proxy. The tool's own variables are put back afterwards.
    /// </summary>
    private static List<JsonObject> GoogleProxies()
    {
        string backslash = ((char)92).ToString();
        string arabicThree = ((char)0x663).ToString();
        const string Proxy = "proxy.example.com";
        (string, string)[] Https(string value) => [("HTTPS_PROXY", value)];
        var cases = new List<(string Name, (string Name, string Value)[] Variables)>
        {
            ("no variables", []),
            ("only NO_PROXY", [("NO_PROXY", "example.com")]),
            ("host and port", Https($"{Proxy}:3128")),
            ("http scheme, port and slash", Https($"http://{Proxy}:3128/")),
            ("http scheme and slash, no port", Https($"http://{Proxy}/")),
            ("upper-case scheme and host", Https("HTTP://Proxy.Example.COM:8080")),
            ("https scheme", Https($"https://{Proxy}")),
            ("socks5 scheme", Https($"socks5://{Proxy}:1080")),
            ("socks4a scheme, no port", Https($"socks4a://{Proxy}")),
            ("socks5h scheme", Https($"socks5h://{Proxy}:1080")),
            ("ftp scheme", Https($"ftp://{Proxy}:21")),
            ("empty port", Https($"{Proxy}:")),
            ("port too large", Https($"{Proxy}:99999")),
            ("port 0", Https($"{Proxy}:0")),
            ("port with a non-ASCII digit", Https($"{Proxy}:80{arabicThree}")),
            ("port with letters after it", Https($"{Proxy}:3128abc")),
            ("IPv6 with a port", Https("[::1]:3128")),
            ("IPv6 without a port", Https("[::1]")),
            ("IPv4 with a port", Https("127.0.0.1:8888")),
            ("IPv4 as one number", Https("2130706433:8080")),
            ("IPv4 in hex", Https("0x7f.0.0.1:8080")),
            ("IPv4 with leading zeros", Https("127.000.000.001:8080")),
            ("a path without a port", Https($"{Proxy}/path")),
            ("an underscore in the host", Https("proxy_one.example.com:3128")),
            ("a host ending in a dot", Https($"{Proxy}.:3128")),
            ("spaces around the value", Https($" {Proxy}:3128 ")),
            ("user and password", Https($"user:secret@{Proxy}:3128")),
            ("escaped user and password", Https($"user%40corp:p%3Ass@{Proxy}:3128")),
            ("doubly escaped user and password", Https($"user%2540corp:p%25ss@{Proxy}:3128")),
            ("broken escapes", Https($"%zz:%4@{Proxy}:3128")),
            ("a colon alone", Https($":@{Proxy}:3128")),
            ("an at sign alone", Https($"@{Proxy}:3128")),
            ("a user alone", Https($"user@{Proxy}:3128")),
            ("a user and an empty password", Https($"u:@{Proxy}:3128")),
            ("an empty user and a password", Https($":pw@{Proxy}:3128")),
            ("a domain and user", Https($"CORP{backslash}me:pw@{Proxy}:3128")),
            ("an at sign in the password", Https($"user:p@ss@{Proxy}:3128")),
            ("a space in the password", Https($"user:pa ss@{Proxy}:3128")),
            ("a non-ASCII password", Https($"user:s%C3%A9cret@{Proxy}:3128")),
            ("a NUL in the password", Https($"user:a%00b@{Proxy}:3128")),
            ("a port after the slash", Https($"{Proxy}/:3128")),
            ("one address, a port after one slash",
                [("HTTP_PROXY", $"http://a:1@{Proxy}/:3128"), ("HTTPS_PROXY", $"http://b:2@{Proxy}/")]),
            ("one address, a port after both slashes",
                [("HTTP_PROXY", $"http://a:1@{Proxy}/:3128"), ("HTTPS_PROXY", $"http://b:2@{Proxy}/:3128")]),
            ("an IPv4 address ending in a dot", Https("127.0.0.1.:3128")),
            ("a host with an empty part", Https("a..b:3128")),
            ("a host starting with a dot", Https(".proxy:3128")),
            ("a host ending in two dots", Https($"{Proxy}..:3128")),
            ("a host of one dot", Https(".:3128")),
            ("a last part of dashes", Https("a.b.-:3128")),
            ("a last part of underscores", Https("a.b._:3128")),
            ("a host of one dash", Https("-:3128")),
            ("a part starting with a dash", Https("-proxy.example.com:3128")),
            ("an empty part beside ALL_PROXY", [("HTTPS_PROXY", ".a:1"), ("ALL_PROXY", "all.example.com:1080")]),
            ("an empty part in HTTP_PROXY beside HTTPS_PROXY",
                [("HTTP_PROXY", "a.b..c:1"), ("HTTPS_PROXY", $"{Proxy}:3128")]),
            ("a path with an empty part", Https("proxy/a..b:3128")),
            ("an empty part beside ALL_PROXY after a path", [("HTTPS_PROXY", "proxy?a..b:1"), ("ALL_PROXY", "all.example.com:1080")]),
            ("a part 64 letters long", Https($"a.{new string('b', 64)}:3128")),
            ("one address, two passwords",
                [("HTTP_PROXY", $"a:1@{Proxy}:3128"), ("HTTPS_PROXY", $"b:2@{Proxy}:3128")]),
            ("one address, a password only for plain addresses",
                [("HTTP_PROXY", $"a:1@{Proxy}:3128"), ("HTTPS_PROXY", $"{Proxy}:3128")]),
            ("one address, a password only for secure addresses",
                [("HTTP_PROXY", $"{Proxy}:3128"), ("HTTPS_PROXY", $"b:2@{Proxy}:3128")]),
            ("one address in two cases",
                [("HTTP_PROXY", "a:1@PROXY.Example.com:3128"), ("HTTPS_PROXY", $"b:2@{Proxy}:3128")]),
            ("one address with and without a slash",
                [("HTTP_PROXY", $"http://a:1@{Proxy}/"), ("HTTPS_PROXY", $"http://b:2@{Proxy}:80")]),
            ("one address with a slash twice",
                [("HTTP_PROXY", $"http://a:1@{Proxy}/"), ("HTTPS_PROXY", $"http://b:2@{Proxy}/")]),
            ("one address, two schemes",
                [("HTTP_PROXY", $"socks5://a:1@{Proxy}:3128"), ("HTTPS_PROXY", $"b:2@{Proxy}:3128")]),
            ("one IPv6 address written two ways",
                [("HTTP_PROXY", "a:1@[0:0::1]:3128"), ("HTTPS_PROXY", "b:2@[::1]:3128")]),
            ("one address through ALL_PROXY", [("ALL_PROXY", $"a:1@{Proxy}:3128")]),
            ("an escaped backslash in the user", Https($"CORP%5Cme:pw@{Proxy}:3128")),
            ("a non-ASCII host", Https($"b{(char)0xFC}cher.example:3128")),
            ("an IPv6 address with a zone", Https("[fe80::1%25eth0]:3128")),
            ("only HTTP_PROXY", [("HTTP_PROXY", "plain.example.com:8080")]),
            ("ALL_PROXY and HTTP_PROXY", [("ALL_PROXY", "all.example.com:1080"), ("HTTP_PROXY", "plain.example.com:8080")]),
            ("CGI with HTTP_PROXY", [("GATEWAY_INTERFACE", "CGI/1.1"), ("HTTP_PROXY", "plain.example.com:8080")]),
            ("CGI with ALL_PROXY", [("GATEWAY_INTERFACE", "CGI/1.1"), ("ALL_PROXY", "all.example.com:1080")]),
            ("an unusable HTTPS_PROXY and ALL_PROXY",
                [("HTTPS_PROXY", $"{Proxy}:99999"), ("ALL_PROXY", "all.example.com:1080")]),
            ("a SOCKS HTTP_PROXY beside HTTPS_PROXY",
                [("HTTP_PROXY", $"socks5://{Proxy}:1080"), ("HTTPS_PROXY", $"{Proxy}:3128")]),
            ("NO_PROXY with spaces, empties and an asterisk",
                [("HTTPS_PROXY", $"{Proxy}:3128"), ("NO_PROXY", " googleapis.com , .Example.org,, *")]),
            ("NO_PROXY with a leading dot", [("HTTPS_PROXY", $"{Proxy}:3128"), ("NO_PROXY", ".example.com")]),
            ("NO_PROXY with a port", [("HTTPS_PROXY", $"{Proxy}:3128"), ("NO_PROXY", "www.example.com:8443")]),
            ("NO_PROXY of an asterisk", [("HTTPS_PROXY", $"{Proxy}:3128"), ("NO_PROXY", "*")]),
            ("NO_PROXY of local addresses",
                [("HTTPS_PROXY", $"{Proxy}:3128"), ("NO_PROXY", "127.0.0.1;localhost, LOCALHOST")]),
            ("NO_PROXY of a whole Google host", [("HTTPS_PROXY", $"{Proxy}:3128"), ("NO_PROXY", "OAuth2.GoogleApis.com")]),
        };

        // Hosts on both sides of .NET's `Uri` host rule.
        cases.AddRange(new[] { "x.-", "x._", "a.-.b", "x.-a.b", "-.-", "x.-.", "a.--", "a.b.-x", "a.b._x", "-.-.-", "1.-", "1.-x", "a.-.-", "_x.example.com" }
            .Select(host => ($"the host {host}", Https($"{host}:3128"))));

        var saved = GProxyVariables.ToDictionary(v => v, v => Environment.GetEnvironmentVariable(v));
        try
        {
            return cases.Select(c => GProxyCase(c.Name, c.Variables)).ToList();
        }
        finally
        {
            foreach (var (name, value) in saved)
            {
                Environment.SetEnvironmentVariable(name, value);
            }
        }
    }

    private static JsonObject GProxyCase(string name, (string Name, string Value)[] variables)
    {
        foreach (string variable in GProxyVariables)
        {
            Environment.SetEnvironmentVariable(variable, null);
        }

        foreach (var (variable, value) in variables)
        {
            Environment.SetEnvironmentVariable(variable, value);
        }

        var result = new JsonObject
        {
            ["name"] = name,
            ["variables"] = new JsonArray(variables.Select(v => (JsonNode?)new JsonArray(v.Name, v.Value)).ToArray()),
        };
        try
        {
            Type type = typeof(HttpClient).Assembly.GetType("System.Net.Http.HttpEnvironmentProxy", throwOnError: true)!;
            object?[] args = [null];
            bool created = (bool)GUnwrap(() =>
                type.GetMethod("TryCreate", BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!.Invoke(null, args)!);
            if (!created)
            {
                result["system"] = true;
                return result;
            }

            var proxy = (IWebProxy)args[0]!;
            var routes = new JsonObject();
            foreach (string probe in GProxyProbes)
            {
                var uri = new Uri(probe);
                Uri? via = proxy.IsBypassed(uri) ? null : proxy.GetProxy(uri);
                routes[probe] = via is null ? null : GShowProxy(via, proxy.Credentials?.GetCredential(via, "Basic"));
            }

            result["routes"] = routes;
        }
        catch (Exception ex)
        {
            result["thrown"] = ex.GetType().Name;
        }

        return result;
    }

    private static JsonObject GShowProxy(Uri via, NetworkCredential? credential)
    {
        JsonNode? credentials = credential switch
        {
            null => null,
            _ when ReferenceEquals(credential, CredentialCache.DefaultNetworkCredentials) => "default",
            _ => new JsonObject
            {
                ["user"] = credential.UserName,
                ["password"] = credential.Password,
                ["domain"] = credential.Domain,
            },
        };
        return new JsonObject
        {
            ["scheme"] = via.Scheme,
            ["host"] = via.Host,
            ["port"] = via.Port,
            ["path"] = via.AbsolutePath,
            ["credentials"] = credentials,
        };
    }

    // ---- Reaching the provider's internal types --------------------------------------------------------------

    private static Type GType(string name) => GoogleAssembly.GetType("Dayflower.Providers.Google." + name, throwOnError: true)!;

    private static object GNew(string type, params object?[] args) => GUnwrap(() =>
        Activator.CreateInstance(GType(type), BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic, null, args, CultureInfo.InvariantCulture)!);

    private static object? GCall(string type, string method, params object?[] args) => GUnwrap(() =>
        GType(type).GetMethod(method, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!.Invoke(null, args));

    private static object? GCallOn(object target, string method, params object?[] args) => GUnwrap(() =>
        target.GetType().GetMethod(method, BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic)!.Invoke(target, args));

    private static T GUnwrap<T>(Func<T> call)
    {
        try
        {
            return call();
        }
        catch (TargetInvocationException ex) when (ex.InnerException is not null)
        {
            ExceptionDispatchInfo.Capture(ex.InnerException).Throw();
            throw;
        }
    }

    // ---- Showing results ---------------------------------------------------------------------------------------

    private static JsonObject? GShowTime(EventTime? time) => time is null
        ? null
        : time.IsAllDay
            ? new JsonObject { ["date"] = time.Date!.Value.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture) }
            : new JsonObject
            {
                ["at"] = time.DateTime!.Value.ToString("yyyy-MM-dd'T'HH:mm:ss.fffffffzzz", CultureInfo.InvariantCulture),
                ["zone"] = time.TimeZone,
            };

    private static string GUtc(DateTimeOffset moment) =>
        moment.UtcDateTime.ToString("yyyy-MM-dd'T'HH:mm:ss.fffffff'Z'", CultureInfo.InvariantCulture);

    private static JsonArray GStrings(IEnumerable<string?> items) => new(items.Select(i => (JsonNode?)i).ToArray());

    private static JsonObject GShowEvent(CalendarEvent e) => new()
    {
        ["account_id"] = e.Key.AccountId,
        ["calendar_id"] = e.Key.CalendarId,
        ["event_id"] = e.Key.EventId,
        ["ical_uid"] = e.ICalUid,
        ["status"] = e.Status.ToString(),
        ["summary"] = e.Summary,
        ["location"] = e.Location,
        ["description"] = e.Description,
        ["start"] = GShowTime(e.Start),
        ["end"] = GShowTime(e.End),
        ["recurrence"] = GStrings(e.Recurrence),
        ["recurring_event_id"] = e.RecurringEventId,
        ["original_start"] = GShowTime(e.OriginalStart),
        ["organizer"] = e.Organizer is { } o
            ? new JsonObject { ["email"] = o.Email, ["display_name"] = o.DisplayName, ["is_self"] = o.IsSelf }
            : null,
        ["attendees"] = new JsonArray(e.Attendees.Select(a => (JsonNode)new JsonObject
        {
            ["email"] = a.Email,
            ["display_name"] = a.DisplayName,
            ["response"] = a.Response.ToString(),
            ["is_self"] = a.IsSelf,
            ["is_organizer"] = a.IsOrganizer,
            ["is_optional"] = a.IsOptional,
            ["is_resource"] = a.IsResource,
            ["comment"] = a.Comment,
        }).ToArray()),
        ["reminders"] = new JsonObject
        {
            ["use_default"] = e.Reminders.UseDefault,
            ["overrides"] = GShowReminders(e.Reminders.Overrides),
        },
        ["conference"] = e.Conference is { } c
            ? new JsonObject
            {
                ["solution_name"] = c.SolutionName,
                ["entry_points"] = new JsonArray(c.EntryPoints.Select(p => (JsonNode)new JsonObject
                {
                    ["kind"] = p.Type,
                    ["uri"] = p.Uri,
                    ["label"] = p.Label,
                }).ToArray()),
            }
            : null,
        ["hangout_link"] = e.HangoutLink,
        ["color_id"] = e.ColorId,
        ["is_busy"] = e.IsBusy,
        ["visibility"] = e.Visibility.ToString(),
        ["kind"] = e.Kind.ToString(),
        ["web_link"] = e.WebLink,
        ["updated"] = e.Updated is { } updated ? GUtc(updated) : null,
        ["guests_can_modify"] = e.GuestsCanModify,
        ["guests_can_invite_others"] = e.GuestsCanInviteOthers,
        ["guests_can_see_other_guests"] = e.GuestsCanSeeOtherGuests,
        ["workspace"] = e.Workspace is { } w
            ? new JsonObject
            {
                ["auto_decline"] = w.AutoDecline.ToString(),
                ["decline_message"] = w.DeclineMessage,
                ["location"] = w.Location?.ToString(),
                ["location_label"] = w.LocationLabel,
            }
            : null,
    };

    private static JsonArray GShowReminders(IEnumerable<Reminder> reminders) =>
        new(reminders.Select(r => (JsonNode)new JsonObject { ["method"] = r.Method.ToString(), ["minutes_before"] = r.MinutesBefore }).ToArray());

    private static JsonObject GShowChange(EventChange change) => new()
    {
        ["id"] = change.EventId,
        ["event"] = change.Event is null ? null : GShowEvent(change.Event),
        ["payload"] = change.Payload,
    };

    /// <summary>What an exception tells a caller: its kind, its text, and what Google said.</summary>
    private static JsonObject GShowError(Exception ex)
    {
        var shown = new JsonObject { ["type"] = ex.GetType().Name, ["message"] = ex.Message };
        switch (ex)
        {
            case GoogleApiException api:
                shown["status"] = (int)api.Status;
                shown["reason"] = api.Reason;
                break;
            case OAuthErrorException oauth:
                shown["error"] = oauth.Error;
                break;
            case MissingPermissionsException missing:
                shown["missing"] = GStrings(missing.Missing);
                break;
        }

        return shown;
    }

    // ---- Reading inputs ------------------------------------------------------------------------------------------

    private static EventTime GTime(JsonNode node) => node["date"] is { } date
        ? EventTime.AllDay(DateOnly.ParseExact((string)date!, "yyyy-MM-dd", CultureInfo.InvariantCulture))
        : EventTime.At(DateTimeOffset.Parse((string)node["at"]!, CultureInfo.InvariantCulture), (string?)node["zone"]);

    private static JsonObject GAt(string at, string? zone = GWarsaw) => new() { ["at"] = at, ["zone"] = zone };

    private static JsonObject GDay(string date) => new() { ["date"] = date };

    private static EventEdit GEdit(JsonNode? o)
    {
        if (o is null)
        {
            return new EventEdit();
        }

        T? Enum<T>(string name) where T : struct, System.Enum =>
            o[name] is { } value ? System.Enum.Parse<T>((string)value!) : null;

        return new EventEdit
        {
            Summary = (string?)o["summary"],
            Location = (string?)o["location"],
            Description = (string?)o["description"],
            Start = o["start"] is { } start ? GTime(start) : null,
            End = o["end"] is { } end ? GTime(end) : null,
            Recurrence = o["recurrence"]?.AsArray().Select(l => (string)l!).ToList(),
            Guests = o["guests"]?.AsArray().Select(g => new GuestEdit((string)g!["email"]!, (bool?)g["optional"] ?? false)).ToList(),
            GuestsCanModify = (bool?)o["guests_can_modify"],
            GuestsCanInviteOthers = (bool?)o["guests_can_invite_others"],
            GuestsCanSeeOtherGuests = (bool?)o["guests_can_see_other_guests"],
            Meet = (bool?)o["meet"],
            Reminders = o["reminders"] is { } r
                ? new ReminderSettings((bool)r["use_default"]!, r["overrides"]!.AsArray()
                    .Select(x => new Reminder(System.Enum.Parse<ReminderMethod>((string)x!["method"]!), (int)x["minutes_before"]!)).ToList())
                : null,
            ColorId = (string?)o["color_id"],
            IsBusy = (bool?)o["is_busy"],
            Visibility = Enum<EventVisibility>("visibility"),
            Kind = Enum<EventKind>("kind"),
            Workspace = o["workspace"] is { } w
                ? new WorkspaceDetails(
                    w["auto_decline"] is { } mode ? System.Enum.Parse<AutoDeclineMode>((string)mode!) : AutoDeclineMode.None,
                    (string?)w["decline_message"],
                    w["location"] is { } kind ? System.Enum.Parse<WorkingLocationType>((string)kind!) : null,
                    (string?)w["location_label"])
                : null,
        };
    }

    /// <summary>A target as the app builds it: the event (from its payload), the occurrence's original start and its times.</summary>
    private static JsonObject GTarget(string payload, JsonObject? original, JsonObject start, JsonObject end) => new()
    {
        ["event"] = payload,
        ["original_start"] = original,
        ["occurrence_start"] = start,
        ["occurrence_end"] = end,
    };

    private static EventTarget GTargetOf(JsonNode t) => new(
        GoogleParser.ParseEvent(GAccount, GCalendar, (string)t["event"]!),
        t["original_start"] is { } original ? GTime(original) : null,
        GTime(t["occurrence_start"]!),
        GTime(t["occurrence_end"]!));

    private static JsonObject GThirdOccurrence() =>
        GTarget(GSeries, GAt("2026-11-19T09:00:00+01:00"), GAt("2026-11-19T09:00:00+01:00"), GAt("2026-11-19T09:30:00+01:00"));

    private static JsonObject GLunch() => GTarget(GOneOff, null, GAt("2026-11-10T12:00:00+01:00"), GAt("2026-11-10T13:00:00+01:00"));

    private static JsonObject GMovedOccurrence() =>
        GTarget(GMoved, GAt("2026-11-19T09:00:00+01:00"), GAt("2026-11-19T14:00:00+01:00"), GAt("2026-11-19T14:30:00+01:00"));

    // ---- Mapping: event and calendar payloads ------------------------------------------------------------------

    private static List<JsonObject> GoogleEvents(string fixtures)
    {
        var cases = new List<JsonObject>();

        void Event(string name, string payload, bool machineDependent = false)
        {
            var shown = new JsonObject { ["name"] = name, ["kind"] = "event", ["payload"] = payload };
            try
            {
                var e = GoogleParser.ParseEvent(GAccount, GCalendar, payload);
                // A time without an offset is read in this PC's own zone, so only whether it was read is kept.
                shown["result"] = machineDependent ? "read" : GShowEvent(e);
            }
            catch (Exception ex)
            {
                shown["throws"] = GShowError(ex);
            }

            cases.Add(shown);
        }

        void CalendarEntry(string name, string payload)
        {
            var shown = new JsonObject { ["name"] = name, ["kind"] = "calendar", ["payload"] = payload };
            try
            {
                using var json = JsonDocument.Parse(payload);
                bool removed = (bool)GCall("Mapping.GoogleCalendarMapper", "IsRemoved", json.RootElement)!;
                shown["removed"] = removed;
                if (!removed)
                {
                    shown["result"] = ShowCalendar((CalendarRecord)GCall("Mapping.GoogleCalendarMapper", "Map", json.RootElement, GAccount)!);
                }
            }
            catch (Exception ex)
            {
                shown["throws"] = GShowError(ex);
            }

            cases.Add(shown);
        }

        // Every item of the recorded Google answers, as Google wrote them.
        using (var events = JsonDocument.Parse(File.ReadAllText(Path.Combine(fixtures, "events.json"))))
        {
            foreach (var item in events.RootElement.GetProperty("items").EnumerateArray())
            {
                Event("fixture: " + item.GetProperty("id").GetString(), item.GetRawText());
            }
        }

        using (var calendars = JsonDocument.Parse(File.ReadAllText(Path.Combine(fixtures, "calendar-list.json"))))
        {
            foreach (var item in calendars.RootElement.GetProperty("items").EnumerateArray())
            {
                CalendarEntry("fixture: " + item.GetProperty("id").GetString(), item.GetRawText());
            }
        }

        Event("the series", GSeries);
        Event("a one-off with guests and a room", GOneOff);
        Event("a moved occurrence", GMoved);
        Event("a yearly all-day series", GAllDaySeries);

        // Shapes Google sends.
        Event("only an ID and a start: the end is the start", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00Z"}}""");
        Event("a cancelled occurrence with only its original start",
              """{"id":"series_20261112T080000Z","status":"cancelled","recurringEventId":"series","originalStartTime":{"dateTime":"2026-11-12T09:00:00+01:00","timeZone":"Europe/Warsaw"}}""");
        Event("a cancelled all-day occurrence", """{"id":"b_20261112","status":"cancelled","recurringEventId":"b","originalStartTime":{"date":"2026-11-12"}}""");
        Event("a tentative event", """{"id":"a","status":"tentative","start":{"date":"2026-11-06"},"end":{"date":"2026-11-07"}}""");
        Event("an unknown status is confirmed", """{"id":"a","status":"pondering","start":{"date":"2026-11-06"}}""");
        Event("a start with a date and a time: the date wins", """{"id":"a","start":{"date":"2026-11-06","dateTime":"2026-11-06T09:00:00Z"}}""");
        Event("a time with milliseconds", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00.123Z"},"updated":"2026-11-01T10:11:12.345Z"}""");
        Event("a time with seven decimals", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00.1234567+01:00"}}""");
        Event("a time with nine decimals", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00.123456789+01:00"}}""");
        Event("a time with eight decimals rounding up", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00.99999999Z"}}""");
        Event("a time with one decimal", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00.5-05:00"}}""");
        Event("offsets of +14:00 and -12:00", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00+14:00"},"end":{"dateTime":"2026-11-06T09:00:00-12:00"}}""");
        Event("a lower-case z", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00z"}}""");
        Event("a lower-case t", """{"id":"a","start":{"dateTime":"2026-11-06t09:00:00Z"}}""");
        Event("a zone that isn't text is none", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00Z","timeZone":5}}""");
        Event("a zone Google doesn't know is kept", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00Z","timeZone":"Mars/Olympus"}}""");
        Event("the first day of the year 1", """{"id":"a","start":{"date":"0001-01-01"},"end":{"date":"0001-01-02"}}""");
        Event("the last moment of 9999", """{"id":"a","start":{"dateTime":"9999-12-31T23:59:59Z"}}""");
        Event("recurrence lines: blanks and nulls dropped",
              """{"id":"a","start":{"date":"2026-11-06"},"recurrence":["RRULE:FREQ=DAILY","","  ",null,"EXDATE;VALUE=DATE:20261107"]}""");
        Event("recurrence that isn't a list is none", """{"id":"a","start":{"date":"2026-11-06"},"recurrence":"RRULE:FREQ=DAILY"}""");
        Event("reminders: own list", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"useDefault":false,"overrides":[{"method":"email","minutes":1440},{"method":"popup","minutes":0}]}}""");
        Event("reminders: none given means the defaults", """{"id":"a","start":{"date":"2026-11-06"}}""");
        Event("reminders: no useDefault means own, empty", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{}}""");
        Event("reminders: an unknown method is a pop-up, no minutes is 0",
              """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"useDefault":false,"overrides":[{"method":"sms","minutes":5},{"method":"email"},{"minutes":-3}]}}""");
        Event("reminders: overrides that aren't a list are none", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"useDefault":false,"overrides":{}}}""");
        Event("organizer and attendees in full",
              """{"id":"a","start":{"date":"2026-11-06"},"organizer":{"email":"boss@example.com","displayName":"Boss","self":false},"attendees":[{"email":"me@example.com","self":true,"responseStatus":"tentative","comment":"Maybe"},{"email":"room@resource.calendar.google.com","resource":true,"optional":true,"organizer":false,"responseStatus":"declined"},{"displayName":"No address","responseStatus":"maybe"},{}]}""");
        Event("an empty organizer", """{"id":"a","start":{"date":"2026-11-06"},"organizer":{}}""");
        Event("attendees that aren't a list are none", """{"id":"a","start":{"date":"2026-11-06"},"attendees":{"email":"x@example.com"}}""");
        Event("a conference: entry points without an address dropped, no type is more",
              """{"id":"a","start":{"date":"2026-11-06"},"conferenceData":{"conferenceSolution":{"name":"Zoom Meeting"},"entryPoints":[{"entryPointType":"video","uri":"https://example.zoom.us/j/1","label":"zoom"},{"entryPointType":"phone"},{"uri":"https://example.com/more"}]}}""");
        Event("a conference without a solution or entry points", """{"id":"a","start":{"date":"2026-11-06"},"conferenceData":{}}""");
        Event("free, private, focus time", """{"id":"a","start":{"date":"2026-11-06"},"transparency":"transparent","visibility":"private","eventType":"focusTime","focusTimeProperties":{"autoDeclineMode":"declineOnlyNewConflictingInvitations","declineMessage":"Focusing"}}""");
        Event("every visibility and kind name", """{"id":"a","start":{"date":"2026-11-06"},"visibility":"confidential","eventType":"birthday"}""");
        Event("public, from Gmail", """{"id":"a","start":{"date":"2026-11-06"},"visibility":"public","eventType":"fromGmail"}""");
        Event("unknown visibility and kind", """{"id":"a","start":{"date":"2026-11-06"},"visibility":"secret","eventType":"party","transparency":"opaque"}""");
        Event("out of office declining everything", """{"id":"a","start":{"date":"2026-11-06"},"eventType":"outOfOffice","outOfOfficeProperties":{"autoDeclineMode":"declineAllConflictingInvitations"},"focusTimeProperties":{"autoDeclineMode":"declineNone","declineMessage":"ignored"}}""");
        Event("out of office with an unknown mode", """{"id":"a","start":{"date":"2026-11-06"},"outOfOfficeProperties":{"autoDeclineMode":"declineSome"}}""");
        Event("working from the office", """{"id":"a","start":{"date":"2026-11-06"},"eventType":"workingLocation","workingLocationProperties":{"type":"officeLocation","officeLocation":{"label":"HQ, floor 3"}}}""");
        Event("working somewhere else", """{"id":"a","start":{"date":"2026-11-06"},"workingLocationProperties":{"type":"customLocation","customLocation":{"label":"Café"}}}""");
        Event("working from home", """{"id":"a","start":{"date":"2026-11-06"},"workingLocationProperties":{"type":"homeOffice","homeOffice":{}}}""");
        Event("working: an office without its details", """{"id":"a","start":{"date":"2026-11-06"},"workingLocationProperties":{"type":"officeLocation"}}""");
        Event("working: an unknown or missing type is home", """{"id":"a","start":{"date":"2026-11-06"},"workingLocationProperties":{}}""");
        Event("guest permissions", """{"id":"a","start":{"date":"2026-11-06"},"guestsCanModify":true,"guestsCanInviteOthers":false,"guestsCanSeeOtherGuests":false}""");
        Event("guest permissions that aren't true or false", """{"id":"a","start":{"date":"2026-11-06"},"guestsCanModify":"true","guestsCanInviteOthers":"false","guestsCanSeeOtherGuests":null}""");
        Event("text fields that aren't text are none", """{"id":"a","start":{"date":"2026-11-06"},"summary":5,"location":true,"description":["x"],"colorId":5,"hangoutLink":{},"htmlLink":null,"iCalUID":1.5}""");
        Event("text in other scripts and escapes",
              """{"id":"a","start":{"date":"2026-11-06"},"summary":"Zażółć gęślą jaźń 🎉 \u00e9\ud83c\udf89 \"quoted\" \\ \/ \n\t","location":"東京","description":"<b>bold</b> &amp; \u2028"}""");
        Event("an all-day end before its start is kept", """{"id":"a","start":{"date":"2026-11-06"},"end":{"date":"2026-11-05"}}""");
        Event("a start that isn't an object falls back to the original start",
              """{"id":"a","start":"2026-11-06","originalStartTime":{"date":"2026-11-07"}}""");
        Event("a start with neither a date nor a time falls back", """{"id":"a","start":{},"originalStartTime":{"date":"2026-11-07"},"end":{}}""");
        Event("an ID that isn't text", """{"id":5,"start":{"date":"2026-11-06"}}""");
        Event("deeply nested unknown fields (64 levels)", "{\"id\":\"a\",\"start\":{\"date\":\"2026-11-06\"},\"x\":" + new string('[', 63) + new string(']', 63) + "}");
        foreach (string fraction in new[] { "12345665", "12345675", "00000005", "00000015", "00000025", "99999995", "000000049999999", "1234567499999999", "123456750000001",
                                             "27564045", "80243325", "56956805", "53227205", "46033365", "54833655", "77328485", "51335905", "26272185" })
        {
            Event("a time with the decimals ." + fraction, "{\"id\":\"a\",\"start\":{\"dateTime\":\"2026-11-06T09:00:00." + fraction + "Z\"}}");
        }

        Event("an offset of -00:00", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00-00:00"}}""");

        // Shapes Google never sends.
        Event("no ID", """{"start":{"date":"2026-11-06"}}""");
        Event("no start at all", """{"id":"a"}""");
        Event("a date that doesn't exist", """{"id":"a","start":{"date":"2026-02-30"}}""");
        Event("a date without leading zeros", """{"id":"a","start":{"date":"2026-11-6"}}""");
        Event("a date with a time", """{"id":"a","start":{"date":"2026-11-06T00:00:00"}}""");
        Event("a time without an offset", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00"}}""", machineDependent: true);
        Event("a time with a space", """{"id":"a","start":{"dateTime":"2026-11-06 09:00:00Z"}}""");
        Event("a time without seconds", """{"id":"a","start":{"dateTime":"2026-11-06T09:00Z"}}""");
        Event("an offset without a colon", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00+0100"}}""");
        Event("an offset of +15:00", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00+15:00"}}""");
        Event("hour 24", """{"id":"a","start":{"dateTime":"2026-11-06T24:00:00Z"}}""");
        Event("a leap second", """{"id":"a","start":{"dateTime":"2026-12-31T23:59:60Z"}}""");
        Event("a time past the end of 9999 in UTC", """{"id":"a","start":{"dateTime":"9999-12-31T23:00:00-05:00"}}""");
        Event("a time before the year 1 in UTC", """{"id":"a","start":{"dateTime":"0001-01-01T01:00:00+05:00"}}""");
        Event("a wide character where the seconds are", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:€0Z"}}""");
        Event("a wide character in the updated time", """{"id":"a","start":{"date":"2026-11-06"},"updated":"2026-11-06T09:00:0🎉Z"}""");
        Event("a time with a leading space", """{"id":"a","start":{"dateTime":" 2026-11-06T09:00:00Z"}}""");
        Event("a time with a decimal comma", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00,5Z"}}""");
        Event("an offset of hours alone", """{"id":"a","start":{"dateTime":"2026-11-06T09:00:00+01"}}""");
        Event("a property name with a broken escape, after the fields read", """{"id":"a","start":{"date":"2026-11-06"},"\ud800":1}""");
        Event("a property name with a broken escape, before the fields read", """{"\ud800":1,"id":"a","start":{"date":"2026-11-06"}}""");
        Event("a broken property name iud800", """{"id":"a","start":{"date":"2026-11-06"},"i\ud800":1}""");
        Event("a broken property name orgud800z", """{"id":"a","start":{"date":"2026-11-06"},"org\ud800z":1}""");
        Event("a broken property name sud800", """{"id":"a","start":{"date":"2026-11-06"},"s\ud800":1}""");
        Event("a broken property name oud800", """{"id":"a","start":{"date":"2026-11-06"},"o\ud800":1}""");
        Event("a broken property name orgud800", """{"id":"a","start":{"date":"2026-11-06"},"org\ud800":1}""");
        Event("a broken property name idud800", """{"id":"a","start":{"date":"2026-11-06"},"id\ud800":1}""");
        Event("a broken property name orgzzzzzzzzud800", """{"id":"a","start":{"date":"2026-11-06"},"orgzzzzzzzz\ud800":1}""");
        Event("a broken property name qud800", """{"id":"a","start":{"date":"2026-11-06"},"q\ud800":1}""");
        Event("a broken property name xud800", """{"id":"a","start":{"date":"2026-11-06"},"x\ud800":1}""");
        Event("a broken property name zzzzudc00", """{"id":"a","start":{"date":"2026-11-06"},"zzzz\udc00":1}""");
        Event("a broken property name inside the start", """{"id":"a","start":{"date":"2026-11-06","x\ud800":1}}""");
        CalendarEntry("a calendar with a broken property name", """{"id":"a","summary":"A","x\ud800":1}""");
        Event("a form feed between values", "{\"id\":\"a\",\f\"start\":{\"date\":\"2026-11-06\"}}");
        Event("a time that isn't a time", """{"id":"a","start":{"dateTime":"soon"}}""");
        Event("an updated time that isn't a time", """{"id":"a","start":{"date":"2026-11-06"},"updated":"yesterday"}""");
        Event("minutes with decimals", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"overrides":[{"method":"popup","minutes":10.5}]}}""");
        Event("minutes written as 10.0", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"overrides":[{"method":"popup","minutes":10.0}]}}""");
        Event("minutes written as 1e1", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"overrides":[{"method":"popup","minutes":1e1}]}}""");
        Event("minutes as text", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"overrides":[{"method":"popup","minutes":"10"}]}}""");
        Event("minutes past a 32-bit number", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"overrides":[{"method":"popup","minutes":2147483648}]}}""");
        Event("a reminder that isn't an object", """{"id":"a","start":{"date":"2026-11-06"},"reminders":{"overrides":[5]}}""");
        Event("reminders that aren't an object", """{"id":"a","start":{"date":"2026-11-06"},"reminders":true}""");
        Event("a recurrence line that isn't text", """{"id":"a","start":{"date":"2026-11-06"},"recurrence":[5]}""");
        Event("an organizer that isn't an object", """{"id":"a","start":{"date":"2026-11-06"},"organizer":"boss@example.com"}""");
        Event("an organizer that is null", """{"id":"a","start":{"date":"2026-11-06"},"organizer":null}""");
        Event("an attendee that isn't an object", """{"id":"a","start":{"date":"2026-11-06"},"attendees":["x@example.com"]}""");
        Event("conference details that are null", """{"id":"a","start":{"date":"2026-11-06"},"conferenceData":null}""");
        Event("entry points that aren't objects", """{"id":"a","start":{"date":"2026-11-06"},"conferenceData":{"entryPoints":[5]}}""");
        Event("workspace details that aren't objects", """{"id":"a","start":{"date":"2026-11-06"},"outOfOfficeProperties":"yes"}""");
        Event("an office label in something that isn't an object", """{"id":"a","start":{"date":"2026-11-06"},"workingLocationProperties":{"type":"officeLocation","officeLocation":"HQ"}}""");
        Event("a broken escape (half of a pair)", """{"id":"a","start":{"date":"2026-11-06"},"summary":"\ud800"}""");
        Event("a broken escape in a field nobody reads", """{"id":"a","start":{"date":"2026-11-06"},"etag":"\udc00"}""");
        Event("the same field twice", """{"id":"first","id":"second","start":{"date":"2026-11-06"}}""");
        Event("deeply nested unknown fields (65 levels)", "{\"id\":\"a\",\"start\":{\"date\":\"2026-11-06\"},\"x\":" + new string('[', 64) + new string(']', 64) + "}");
        Event("not JSON", "{\"id\":");
        Event("empty text", "");
        Event("a list instead of an object", "[]");
        Event("null", "null");
        Event("a comment", """{"id":"a",/* note */"start":{"date":"2026-11-06"}}""");
        Event("a trailing comma", """{"id":"a","start":{"date":"2026-11-06"},}""");
        Event("text after the object", """{"id":"a","start":{"date":"2026-11-06"}} x""");

        // Calendar list entries.
        CalendarEntry("a calendar in full",
                 """{"id":"team@group.calendar.google.com","summary":"Team","summaryOverride":"My team","timeZone":"Europe/Warsaw","backgroundColor":"#9fe1e7","foregroundColor":"#000000","accessRole":"writer","primary":false,"selected":true,"defaultReminders":[{"method":"popup","minutes":10},{"method":"email","minutes":60}]}""");
        CalendarEntry("a calendar without a name is its ID", """{"id":"x@group.calendar.google.com"}""");
        CalendarEntry("each access role", """{"id":"a","summary":"A","accessRole":"owner","primary":true}""");
        CalendarEntry("free/busy access", """{"id":"a","summary":"A","accessRole":"freeBusyReader"}""");
        CalendarEntry("an unknown access role is reader", """{"id":"a","summary":"A","accessRole":"superuser","selected":false}""");
        CalendarEntry("a deleted calendar", """{"id":"a","deleted":true}""");
        CalendarEntry("a hidden calendar", """{"id":"a","summary":"A","hidden":true}""");
        CalendarEntry("deleted that isn't true", """{"id":"a","summary":"A","deleted":"true","hidden":false}""");
        CalendarEntry("default reminders that aren't a list", """{"id":"a","summary":"A","defaultReminders":{}}""");
        CalendarEntry("colours that aren't text", """{"id":"a","summary":5,"backgroundColor":1,"timeZone":null}""");
        CalendarEntry("no ID", """{"summary":"A"}""");
        CalendarEntry("default reminder minutes as text", """{"id":"a","defaultReminders":[{"method":"popup","minutes":"10"}]}""");
        CalendarEntry("a removed calendar without an ID", """{"deleted":true}""");
        return cases;
    }

    // ---- The writer: insert and patch bodies -------------------------------------------------------------------

    private static readonly Regex MeetRequestId = new("\"requestId\":\"([0-9a-f]{32})\"");

    /// <summary>A body as sent; a Meet request ID, a fresh GUID each time, is checked and replaced.</summary>
    private static string GBodyText(string text)
    {
        var match = MeetRequestId.Match(text);
        return match.Success ? text.Replace(match.Groups[1].Value, "<request-id>", StringComparison.Ordinal) : text;
    }

    private static List<JsonObject> GoogleWrites()
    {
        var cases = new List<JsonObject>();

        void Build(string name, JsonObject edit, string? current = null)
        {
            var shown = new JsonObject { ["name"] = name, ["kind"] = "build", ["edit"] = edit.DeepClone(), ["current"] = current };
            try
            {
                using var doc = current is null ? null : JsonDocument.Parse(current);
                var body = (JsonObject)GCall("Mapping.GoogleEventWriter", "Build", GEdit(edit), doc?.RootElement)!;
                shown["body"] = GBodyText(body.ToJsonString());
            }
            catch (Exception ex)
            {
                shown["throws"] = GShowError(ex);
            }

            cases.Add(shown);
        }

        void Continuation(string name, string series, JsonObject start, JsonObject end, string[] recurrence, JsonObject edit)
        {
            var shown = new JsonObject
            {
                ["name"] = name, ["kind"] = "continuation", ["series"] = series, ["start"] = start, ["end"] = end,
                ["recurrence"] = GStrings(recurrence), ["edit"] = edit.DeepClone(),
            };
            using var doc = JsonDocument.Parse(series);
            var body = (JsonObject)GCall("Mapping.GoogleEventWriter", "ContinuationOf", doc.RootElement, GTime(start), GTime(end),
                                         (IReadOnlyList<string>)recurrence, GEdit(edit))!;
            shown["body"] = GBodyText(body.ToJsonString());
            cases.Add(shown);
        }

        void TargetId(string name, JsonObject target)
        {
            var id = (string)GCall("GoogleCalendarConnection", "TargetId", GTargetOf(target))!;
            cases.Add(new JsonObject { ["name"] = name, ["kind"] = "target_id", ["target"] = target, ["id"] = id });
        }

        void Slot(string name, string series, JsonObject originalStart)
        {
            var calendarEvent = GoogleParser.ParseEvent(GAccount, GCalendar, series);
            var slot = ((EventTime Start, EventTime End))GCall("GoogleCalendarConnection", "Slot", calendarEvent, GTime(originalStart))!;
            cases.Add(new JsonObject
            {
                ["name"] = name, ["kind"] = "slot", ["series"] = series, ["original_start"] = originalStart,
                ["start"] = GShowTime(slot.Start), ["end"] = GShowTime(slot.End),
            });
        }

        Build("nothing", new JsonObject());
        Build("every text field", new JsonObject { ["summary"] = "Plan", ["location"] = "Room 1", ["description"] = "Notes" });
        Build("empty text is sent", new JsonObject { ["summary"] = "", ["location"] = "", ["description"] = "" });
        Build("text that JSON escapes", new JsonObject
        {
            ["summary"] = "Zażółć 🎉 <b>\"x\"</b> & 'y' + `z` \\ / é",
            ["description"] = "line\nnext\ttab\r\u0001\u007f\u2028\u2029\ufeff",
            ["location"] = "東京 🎉",
        });
        Build("every ASCII character", new JsonObject { ["summary"] = new string(Enumerable.Range(0, 128).Select(i => (char)i).ToArray()) });
        Build("the ends of the planes", new JsonObject { ["summary"] = "\u0080\u00ff\u0100\ud7ff\ue000\ufffd\uffff\U00010000\U0010FFFF" });
        Build("a timed start and end", new JsonObject { ["start"] = GAt("2026-11-20T15:00:00+01:00"), ["end"] = GAt("2026-11-20T16:00:00+01:00") });
        Build("a time with seconds' fractions and no zone",
              new JsonObject { ["start"] = GAt("2026-11-20T15:00:00.5+05:30", null), ["end"] = GAt("2026-11-20T16:00:00.9999999-03:00", null) });
        Build("all-day", new JsonObject { ["start"] = GDay("2026-11-20"), ["end"] = GDay("2026-11-21") });
        Build("recurrence lines, and none", new JsonObject { ["recurrence"] = GStrings(["RRULE:FREQ=WEEKLY;BYDAY=MO", "EXDATE:20261123T090000Z"]) });
        Build("stop repeating", new JsonObject { ["recurrence"] = new JsonArray() });
        Build("new guests", new JsonObject
        {
            ["guests"] = new JsonArray(
                new JsonObject { ["email"] = "anna@example.com" },
                new JsonObject { ["email"] = "bob@example.com", ["optional"] = true },
                new JsonObject { ["email"] = "ANNA@example.com", ["optional"] = true }),
        });
        Build("guests against the current list: answers, the user and rooms kept", new JsonObject
        {
            ["guests"] = new JsonArray(
                new JsonObject { ["email"] = "Anna@Example.com" },
                new JsonObject { ["email"] = "bob@example.com", ["optional"] = true },
                new JsonObject { ["email"] = "carol@example.com" }),
        }, GOneOff);
        Build("an optional guest made required", new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "anna@example.com" }) },
              """{"attendees":[{"email":"anna@example.com","optional":true,"responseStatus":"tentative","additionalGuests":2,"x":1.50}]}""");
        Build("no guests at all", new JsonObject { ["guests"] = new JsonArray() }, GOneOff);
        Build("a current attendee with a property name that can't be read", new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "a@example.com" }) },
              """{"attendees":[{"email":"a@example.com","\ud800":1}]}""");
        Build("a changed attendee with a property twice", new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "a@example.com", ["optional"] = true }) },
              """{"attendees":[{"email":"a@example.com","comment":"x","comment":"y"}]}""");
        Build("an untouched attendee with a property twice", new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "a@example.com" }) },
              """{"attendees":[{"email":"me@example.com","self":true,"n":1.50,"n":2},{"email":"a@example.com"}]}""");
        Build("a current event with a broken property name", new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "a@example.com" }) },
              """{"attendees":[{"email":"a@example.com"}],"x\ud800":1}""");
        Build("a dropped guest with a broken property name", new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "b@example.com" }) },
              """{"attendees":[{"email":"a@example.com","x\ud800":1},{"email":"b@example.com"}]}""");
        Build("a dropped guest with a property twice", new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "b@example.com" }) },
              """{"attendees":[{"email":"a@example.com","n":1,"n":2},{"email":"b@example.com"}]}""");
        Build("current attendees without addresses or as a non-list",
              new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "a@example.com" }) },
              """{"attendees":[{"displayName":"No address"},{"email":"b@example.com","self":"true"}]}""");
        Build("guest permissions", new JsonObject { ["guests_can_modify"] = true, ["guests_can_invite_others"] = false, ["guests_can_see_other_guests"] = false });
        Build("a Meet link asked for", new JsonObject { ["meet"] = true });
        Build("a Meet link the event already has", new JsonObject { ["meet"] = true }, """{"conferenceData":{"conferenceId":"x"}}""");
        Build("a Meet link where the details aren't an object", new JsonObject { ["meet"] = true }, """{"conferenceData":null}""");
        Build("no Meet link", new JsonObject { ["meet"] = false }, """{"conferenceData":{"conferenceId":"x"}}""");
        Build("own reminders", new JsonObject
        {
            ["reminders"] = new JsonObject
            {
                ["use_default"] = false,
                ["overrides"] = new JsonArray(
                    new JsonObject { ["method"] = "Popup", ["minutes_before"] = 10 },
                    new JsonObject { ["method"] = "Email", ["minutes_before"] = 1440 }),
            },
        });
        Build("default reminders drop the list", new JsonObject
        {
            ["reminders"] = new JsonObject
            {
                ["use_default"] = true,
                ["overrides"] = new JsonArray(new JsonObject { ["method"] = "Popup", ["minutes_before"] = 10 }),
            },
        });
        Build("a colour, busy, private", new JsonObject { ["color_id"] = "11", ["is_busy"] = true, ["visibility"] = "Private" });
        Build("the calendar's colour, free, default visibility", new JsonObject { ["color_id"] = "", ["is_busy"] = false, ["visibility"] = "Default" });
        Build("public and confidential", new JsonObject { ["visibility"] = "Confidential" });
        Build("out of office", new JsonObject
        {
            ["summary"] = "Away", ["is_busy"] = false, ["kind"] = "OutOfOffice",
            ["workspace"] = new JsonObject { ["auto_decline"] = "AllConflicting", ["decline_message"] = "Back Monday" },
        });
        Build("out of office without details", new JsonObject { ["kind"] = "OutOfOffice" });
        Build("focus time", new JsonObject { ["kind"] = "FocusTime", ["workspace"] = new JsonObject { ["auto_decline"] = "NewInvitations" } });
        Build("working from the office", new JsonObject
        {
            ["visibility"] = "Private", ["kind"] = "WorkingLocation",
            ["workspace"] = new JsonObject { ["location"] = "Office", ["location_label"] = "HQ" },
        });
        Build("working somewhere else", new JsonObject
        {
            ["kind"] = "WorkingLocation", ["workspace"] = new JsonObject { ["location"] = "Custom", ["location_label"] = "Café" },
        });
        Build("working from home", new JsonObject { ["kind"] = "WorkingLocation" });
        Build("an office without a label", new JsonObject { ["kind"] = "WorkingLocation", ["workspace"] = new JsonObject { ["location"] = "Office" } });
        Build("a kind that needs nothing", new JsonObject { ["kind"] = "Birthday", ["summary"] = "x" });
        Build("everything at once", new JsonObject
        {
            ["summary"] = "All", ["location"] = "L", ["description"] = "D",
            ["start"] = GAt("2026-11-20T15:00:00+01:00"), ["end"] = GAt("2026-11-20T16:00:00+01:00"),
            ["recurrence"] = GStrings(["RRULE:FREQ=DAILY;COUNT=2"]),
            ["guests"] = new JsonArray(new JsonObject { ["email"] = "anna@example.com" }),
            ["guests_can_modify"] = false, ["meet"] = true,
            ["reminders"] = new JsonObject { ["use_default"] = true, ["overrides"] = new JsonArray() },
            ["color_id"] = "3", ["is_busy"] = true, ["visibility"] = "Public",
        }, GSeries);

        Continuation("a split: Google's own fields dropped, the edit on top", GSeries,
                     GAt("2026-11-19T09:00:00+01:00"), GAt("2026-11-19T09:30:00+01:00"), ["RRULE:FREQ=WEEKLY;COUNT=8"],
                     new JsonObject { ["summary"] = "Renamed" });
        Continuation("a split keeping unknown fields, numbers and escapes as Google wrote them",
                     """{"id":"s","etag":"\"e\"","summary":"S\u00e9rie <b>","start":{"dateTime":"2026-11-05T09:00:00+01:00","timeZone":"Europe/Warsaw"},"end":{"dateTime":"2026-11-05T09:30:00+01:00","timeZone":"Europe/Warsaw"},"recurrence":["RRULE:FREQ=DAILY"],"x-custom":{"n":1.50,"big":12345678901234567890,"e":1E+2,"neg":-0,"list":[true,null]},"locked":true,"privateCopy":false,"attendees":[{"email":"me@example.com","self":true}],"conferenceData":{"conferenceId":"abc"}}""",
                     GAt("2026-11-10T10:00:00+01:00"), GAt("2026-11-10T10:30:00+01:00"), ["RRULE:FREQ=DAILY"],
                     new JsonObject { ["guests"] = new JsonArray(new JsonObject { ["email"] = "new@example.com" }), ["meet"] = true });
        Continuation("a split keeping an unknown field with a property twice",
                     """{"id":"s","start":{"date":"2026-11-02"},"end":{"date":"2026-11-03"},"recurrence":["RRULE:FREQ=DAILY"],"x":{"n":1,"n":2}}""",
                     GDay("2026-11-05"), GDay("2026-11-06"), ["RRULE:FREQ=DAILY"], new JsonObject());
        Continuation("a split whose dropped and replaced fields can't be copied",
                     """{"id":"s","creator":{"email":"c@example.com","x\ud800":1},"organizer":{"email":"o@example.com","email":"p@example.com"},"start":{"date":"2026-11-02","x\ud800":1},"end":{"date":"2026-11-03"},"recurrence":["RRULE:FREQ=DAILY"]}""",
                     GDay("2026-11-05"), GDay("2026-11-06"), ["RRULE:FREQ=DAILY"], new JsonObject());
        Continuation("a split of an all-day series", GAllDaySeries, GDay("2027-03-14"), GDay("2027-03-15"), ["RRULE:FREQ=YEARLY"], new JsonObject());

        TargetId("a one-off is its own ID", GLunch());
        TargetId("an occurrence of a series", GThirdOccurrence());
        TargetId("an occurrence of a split series keeps the original name",
                 GTarget(GSeries.Replace("\"id\":\"series\"", "\"id\":\"series_R20261105T080000\"", StringComparison.Ordinal),
                         GAt("2026-11-19T09:00:00+01:00"), GAt("2026-11-19T09:00:00+01:00"), GAt("2026-11-19T09:30:00+01:00")));
        TargetId("a split all-day series' name", GTarget(GAllDaySeries.Replace("\"id\":\"birthday\"", "\"id\":\"birthday_R20270314\"", StringComparison.Ordinal),
                                                         GDay("2028-03-14"), GDay("2028-03-14"), GDay("2028-03-15")));
        TargetId("an all-day occurrence", GTarget(GAllDaySeries, GDay("2027-03-14"), GDay("2027-03-14"), GDay("2027-03-15")));
        TargetId("a series without an original start is itself", GTarget(GSeries, null, GAt("2026-11-05T09:00:00+01:00"), GAt("2026-11-05T09:30:00+01:00")));
        TargetId("a moved occurrence is its own ID", GMovedOccurrence());
        TargetId("an original start with fractions", GTarget(GSeries, GAt("2026-11-19T09:00:00.9+01:00"), GAt("2026-11-19T09:00:00+01:00"), GAt("2026-11-19T09:30:00+01:00")));

        Slot("a timed slot keeps the series' length", GSeries, GAt("2026-11-19T09:00:00+01:00"));
        Slot("a slot without a zone takes the series'", GSeries, GAt("2026-11-19T09:00:00+01:00", null));
        Slot("an all-day slot keeps the days", """{"id":"t","start":{"date":"2026-11-02"},"end":{"date":"2026-11-05"},"recurrence":["RRULE:FREQ=WEEKLY"]}""", GDay("2026-11-09"));
        Slot("an all-day slot of a series with a timed end is a day",
             """{"id":"t","start":{"date":"2026-11-02"},"end":{"dateTime":"2026-11-02T10:00:00Z"},"recurrence":["RRULE:FREQ=WEEKLY"]}""", GDay("2026-11-09"));
        Slot("an all-day slot of an end before the start is a day",
             """{"id":"t","start":{"date":"2026-11-02"},"end":{"date":"2026-11-01"},"recurrence":["RRULE:FREQ=WEEKLY"]}""", GDay("2026-11-09"));
        Slot("a timed slot of an all-day series", GAllDaySeries, GAt("2027-03-14T00:00:00+01:00"));
        return cases;
    }

    // ---- HTTP exchanges ------------------------------------------------------------------------------------------

    /// <summary>A scripted conversation: Google's answers by address fragment, and the calls made one after another.</summary>
    private sealed class GExchange(string name)
    {
        public string Name { get; } = name;

        public List<(string Fragment, int Status, string Body, string? ContentType)> Script { get; } = [];

        public List<JsonObject> Ops { get; } = [];

        public GExchange On(string fragment, int status, string body)
        {
            Script.Add((fragment, status, body, null));
            return this;
        }

        /// <summary>An answer labelled with its own content type, its text sent as UTF-8.</summary>
        public GExchange OnLabelled(string fragment, int status, string body, string contentType)
        {
            Script.Add((fragment, status, body, contentType));
            return this;
        }

        public GExchange Token() => On("oauth2.googleapis.com/token", 200, GToken);

        public GExchange Do(JsonObject op)
        {
            Ops.Add(op);
            return this;
        }
    }

    /// <summary>
    /// Answers from the script the way the C# tests' FakeHttp does (the first fragment registered that the address
    /// contains and that has answers left; each answer once, the last one for good), and logs each request as sent.
    /// </summary>
    private sealed class GFakeHttp : HttpMessageHandler
    {
        private readonly List<(string Fragment, Queue<(int Status, string Body, string? ContentType)> Answers)> _routes = [];

        public GFakeHttp(IEnumerable<(string Fragment, int Status, string Body, string? ContentType)> script)
        {
            foreach (var (fragment, status, body, contentType) in script)
            {
                var route = _routes.FirstOrDefault(r => r.Fragment == fragment);
                if (route.Answers is null)
                {
                    route = (fragment, new Queue<(int, string, string?)>());
                    _routes.Add(route);
                }

                route.Answers.Enqueue((status, body, contentType));
            }
        }

        public List<JsonObject> Requests { get; } = [];

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            string url = request.RequestUri!.AbsoluteUri;
            string? body = request.Content is null ? null : Encoding.UTF8.GetString(await request.Content.ReadAsByteArrayAsync(cancellationToken));
            Requests.Add(new JsonObject
            {
                ["method"] = request.Method.Method,
                ["url"] = url,
                ["authorization"] = request.Headers.Authorization?.ToString(),
                ["content_type"] = request.Content?.Headers.ContentType?.ToString(),
                ["body"] = body,
            });

            foreach (var (fragment, answers) in _routes)
            {
                if (url.Contains(fragment, StringComparison.Ordinal) && answers.Count > 0)
                {
                    var (status, text, contentType) = answers.Count > 1 ? answers.Dequeue() : answers.Peek();
                    HttpContent content = contentType is null
                        ? new StringContent(text, Encoding.UTF8, "application/json")
                        : GLabelled(text, contentType);
                    return new HttpResponseMessage((HttpStatusCode)status) { Content = content };
                }
            }

            return new HttpResponseMessage(HttpStatusCode.NotFound)
            {
                Content = new StringContent("""{"error":{"code":404,"message":"No fake for this address"}}""", Encoding.UTF8, "application/json"),
            };
        }
    }

    /// <summary>A body as UTF-8 bytes with the content type given, passed on as a server would send it, unchecked.</summary>
    private static HttpContent GLabelled(string text, string contentType)
    {
        var content = new ByteArrayContent(Encoding.UTF8.GetBytes(text));
        content.Headers.TryAddWithoutValidation("Content-Type", contentType);
        return content;
    }

    private sealed class GClock : TimeProvider
    {
        public DateTimeOffset Now { get; set; } = new(2026, 11, 6, 8, 0, 0, TimeSpan.Zero);

        public override DateTimeOffset GetUtcNow() => Now;
    }

    private static JsonObject GOp(string op, params (string Key, JsonNode? Value)[] fields)
    {
        var o = new JsonObject { ["op"] = op };
        foreach (var (key, value) in fields)
        {
            o[key] = value;
        }

        return o;
    }

    private static List<JsonObject> GoogleExchanges(string fixtures)
    {
        string calendarList = File.ReadAllText(Path.Combine(fixtures, "calendar-list.json"));
        string events = File.ReadAllText(Path.Combine(fixtures, "events.json"));
        const string NoBody = "";
        static string Echo(string id, string summary = "Saved") =>
            $$$"""{"id":"{{{id}}}","status":"confirmed","summary":"{{{summary}}}","start":{"dateTime":"2026-11-19T09:00:00+01:00"},"end":{"dateTime":"2026-11-19T09:30:00+01:00"}}""";
        static string Error(int code, string message, string? reason = null) => reason is null
            ? $$$"""{"error":{"code":{{{code}}},"message":"{{{message}}}"}}"""
            : $$$"""{"error":{"code":{{{code}}},"message":"{{{message}}}","errors":[{"domain":"usageLimits","reason":"{{{reason}}}","message":"{{{message}}}"}]}}""";

        JsonObject Calendars(string? token = null) => GOp("calendar_changes", ("token", token));
        JsonObject Events(string? token = null, string calendar = GCalendar) => GOp("event_changes", ("calendar", calendar), ("token", token));

        var all = new List<GExchange>
        {
            // Calendar list.
            new GExchange("calendar list: the recorded answer, hidden and deleted calendars dropped").Token()
                .On("users/me/calendarList", 200, calendarList).Do(Calendars()),
            new GExchange("calendar list: two pages, the token from the last").Token()
                .On("pageToken=p%2B2", 200, """{"items":[{"id":"b","summary":"B"}],"nextSyncToken":"list-2"}""")
                .On("users/me/calendarList", 200, """{"items":[{"id":"a","summary":"A","accessRole":"owner","primary":true}],"nextPageToken":"p+2","nextSyncToken":"ignored"}""")
                .Do(Calendars()),
            new GExchange("calendar list: an incremental sync sends its token, escaped").Token()
                .On("users/me/calendarList", 200, """{"items":[{"id":"a","deleted":true}],"nextSyncToken":"list-3"}""")
                .Do(Calendars("a+b/c=d é&x")),
            new GExchange("calendar list: no token in the answer").Token()
                .On("users/me/calendarList", 200, """{"items":[]}""").Do(Calendars("t")),
            new GExchange("calendar list: items that aren't a list are no items").Token()
                .On("users/me/calendarList", 200, """{"items":{"id":"a"},"nextSyncToken":5}""").Do(Calendars()),
            new GExchange("calendar list: an entry without an ID fails the sync").Token()
                .On("users/me/calendarList", 200, """{"items":[{"id":"a"},{"summary":"no id"}],"nextSyncToken":"s"}""").Do(Calendars()),
            new GExchange("calendar list: an entry Google can't have written fails the sync").Token()
                .On("users/me/calendarList", 200, """{"items":[{"id":"a","defaultReminders":[{"minutes":"5"}]}]}""").Do(Calendars()),
            new GExchange("calendar list: an answer that isn't JSON").Token()
                .On("users/me/calendarList", 200, "<html>Sorry</html>").Do(Calendars()),
            new GExchange("calendar list: a removed entry without an ID").Token()
                .On("users/me/calendarList", 200, """{"items":[{"id":"a","summary":"A"},{"deleted":true}],"nextSyncToken":"s"}""").Do(Calendars()),
            new GExchange("calendar list: an answer that is a list").Token()
                .On("users/me/calendarList", 200, "[]").Do(Calendars()),

            // Event sync.
            new GExchange("events: the recorded answer").Token()
                .On("/events?", 200, events).Do(Events()),
            new GExchange("events: pages combined, the token from the last page").Token()
                .On("pageToken=p2", 200, """{"items":[{"id":"b","start":{"date":"2026-11-07"}}],"nextSyncToken":"sync-2"}""")
                .On("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"}}],"nextPageToken":"p2","nextSyncToken":"ignored"}""")
                .Do(Events("sync-1")),
            new GExchange("events: unreadable events are skipped and the sync goes on").Token()
                .On("/events?", 200, """
                    {"items":[
                      {"id":"good","start":{"date":"2026-11-06"}},
                      {"id":"no-start"},
                      {"start":{"date":"2026-11-06"}},
                      {"id":"bad-date","start":{"date":"2026-02-30"}},
                      {"id":"bad-organizer","start":{"date":"2026-11-06"},"organizer":"x"},
                      {"id":"bad-minutes","start":{"date":"2026-11-06"},"reminders":{"overrides":[{"minutes":1.5}]}},
                      {"id":"bad-text","start":{"date":"2026-11-06"},"summary":"\ud800"},
                      {"id":"good-2","start":{"date":"2026-11-07"}}],
                     "nextSyncToken":"sync-3"}
                    """).Do(Events()),
            new GExchange("events: an item that isn't an object fails the sync").Token()
                .On("/events?", 200, """{"items":[{"id":"good","start":{"date":"2026-11-06"}},5],"nextSyncToken":"s"}""").Do(Events()),
            new GExchange("events: nesting inside an item up to the reader's limit").Token()
                .On("/events?", 200, "{\"items\":[{\"id\":\"a\",\"start\":{\"date\":\"2026-11-06\"},\"x\":" + new string('[', 61) + new string(']', 61) + "}]}").Do(Events()),
            new GExchange("events: nesting past the reader's limit fails the page").Token()
                .On("/events?", 200, "{\"items\":[{\"id\":\"a\",\"start\":{\"date\":\"2026-11-06\"},\"x\":" + new string('[', 62) + new string(']', 62) + "}]}").Do(Events()),
            new GExchange("events: an event past the end of 9999 is skipped").Token()
                .On("/events?", 200, """{"items":[{"id":"good","start":{"date":"2026-11-06"}},{"id":"far","start":{"dateTime":"9999-12-31T23:00:00-05:00"}}],"nextSyncToken":"s"}""")
                .Do(Events()),
            new GExchange("events: a cancelled one-off is a removal, a cancelled occurrence is kept").Token()
                .On("/events?", 200, """
                    {"items":[
                      {"id":"gone","status":"cancelled"},
                      {"id":"series_20261112T080000Z","status":"cancelled","recurringEventId":"series","originalStartTime":{"dateTime":"2026-11-12T09:00:00+01:00"}},
                      {"id":"broken-cancel","status":"cancelled","recurringEventId":"series"}],
                     "nextSyncToken":"s"}
                    """).Do(Events("t1")),
            new GExchange("events: 410 with a sync token means it expired").Token()
                .On("/events?", 410, Error(410, "Sync token is no longer valid, a full sync is required.", "fullSyncRequired")).Do(Events("old")),
            new GExchange("events: 410 on a full sync is a Google error").Token()
                .On("/events?", 410, Error(410, "Gone")).Do(Events()),
            new GExchange("events: a calendar ID that needs escaping").Token()
                .On("/events?", 200, """{"items":[],"nextSyncToken":"s"}""")
                .Do(Events(calendar: "team #1/a+b@group.calendar.google.com"))
                .Do(Events("x", calendar: "zażółć ~._-!*'()")),
            new GExchange("events: an answer starting with a byte-order mark").Token()
                .On("/events?", 200, "\uFEFF" + """{"items":[{"id":"a","start":{"date":"2026-11-06"}}],"nextSyncToken":"s"}""").Do(Events()),
            new GExchange("api: a rate limit with a byte-order mark").Token()
                .On("users/me/calendarList", 403, "\uFEFF" + Error(403, "Rate Limit Exceeded", "rateLimitExceeded"))
                .On("users/me/calendarList", 200, """{"items":[],"nextSyncToken":"s"}""").Do(Calendars()),
            new GExchange("token: invalid_grant with a byte-order mark")
                .On("oauth2.googleapis.com/token", 400, "\uFEFF" + """{"error":"invalid_grant"}""").Do(Calendars()),
            new GExchange("events: an item with a broken property name beside a good one").Token()
                .On("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"},"x\ud800":1},{"id":"b","start":{"date":"2026-11-07"}}],"nextSyncToken":"s"}""").Do(Events()),
            new GExchange("api: a rate limit with a broken property name").Token()
                .On("users/me/calendarList", 403, """{"error":{"code":403,"message":"Rate","errors":[{"reason":"rateLimitExceeded"}],"x\ud800":1}}""")
                .On("users/me/calendarList", 200, """{"items":[],"nextSyncToken":"s"}""").Do(Calendars()),
            new GExchange("token: invalid_grant with a broken property name")
                .On("oauth2.googleapis.com/token", 400, """{"error":"invalid_grant","x\ud800":1}""").Do(Calendars()),
            new GExchange("events: an answer labelled ISO-8859-1").Token()
                .OnLabelled("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"},"summary":"Café"}],"nextSyncToken":"s"}""", "application/json; charset=iso-8859-1").Do(Events()),
            new GExchange("events: an answer labelled with a character set that doesn't exist").Token()
                .OnLabelled("/events?", 200, """{"items":[],"nextSyncToken":"s"}""", "application/json; charset=foo").Do(Events()),
            new GExchange("events: an answer labelled UTF-8 in capitals and quotes").Token()
                .OnLabelled("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"}}],"nextSyncToken":"s"}""", "application/json; charset=\"UTF-8\"").Do(Events()),
            new GExchange("events: an answer without a character set").Token()
                .OnLabelled("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"}}],"nextSyncToken":"s"}""", "application/json").Do(Events()),
            new GExchange("events: a UTF-8 label hidden in a quoted value").Token()
                .OnLabelled("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"},"summary":"Café"}],"nextSyncToken":"s"}""", "application/json; x=\"; charset=utf-8\"; charset=iso-8859-1").Do(Events()),
            new GExchange("events: a UTF-8 label hidden in a quoted value, then US-ASCII").Token()
                .OnLabelled("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"},"summary":"Café"}],"nextSyncToken":"s"}""", "application/json; x=\"a;charset=utf-8\"; charset=us-ascii").Do(Events()),
            new GExchange("events: a quoted ISO-8859-1 label").Token()
                .OnLabelled("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"},"summary":"Café"}],"nextSyncToken":"s"}""", "application/json; charset=\"iso-8859-1\"").Do(Events()),
            new GExchange("events: a label with a semicolon at its end").Token()
                .OnLabelled("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"},"summary":"Café"}],"nextSyncToken":"s"}""", "application/json; charset=utf-8;").Do(Events()),
            new GExchange("events: a label .NET reads as UTF-8 by another name").Token()
                .OnLabelled("/events?", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"},"summary":"Café"}],"nextSyncToken":"s"}""", "application/json; charset=unicode-1-1-utf-8").Do(Events()),
            new GExchange("api: a server error page labelled ISO-8859-1 is retried").Token()
                .OnLabelled("users/me/calendarList", 503, "<html>Bad gateway</html>", "text/html; charset=iso-8859-1")
                .On("users/me/calendarList", 200, """{"items":[],"nextSyncToken":"s"}""").Do(Calendars()),
            new GExchange("token: invalid_grant labelled ISO-8859-1")
                .OnLabelled("oauth2.googleapis.com/token", 400, """{"error":"invalid_grant"}""", "application/json; charset=ISO-8859-1").Do(Calendars()),
            new GExchange("events: no items and no token").Token()
                .On("/events?", 200, "{}").Do(Events()),

            // Errors, retries and tokens.
            new GExchange("api: 401 refreshes the token once and retries").Token()
                .On("oauth2.googleapis.com/token", 200, """{"access_token":"access-2","expires_in":3599}""")
                .On("users/me/calendarList", 401, Error(401, "Invalid Credentials"))
                .On("users/me/calendarList", 200, """{"items":[],"nextSyncToken":"s"}""").Do(Calendars()),
            new GExchange("api: a renewal counts as a try").Token()
                .On("oauth2.googleapis.com/token", 200, """{"access_token":"access-2","expires_in":3599}""")
                .On("users/me/calendarList", 401, Error(401, "Invalid Credentials"))
                .On("users/me/calendarList", 503, Error(503, "Backend Error", "backendError")).Do(Calendars()),
            new GExchange("api: 401 twice means signing in again").Token()
                .On("users/me/calendarList", 401, Error(401, "Invalid Credentials", "authError")).Do(Calendars()),
            new GExchange("api: a rate limit is retried with growing waits").Token()
                .On("users/me/calendarList", 403, Error(403, "Rate Limit Exceeded", "rateLimitExceeded"))
                .On("users/me/calendarList", 403, Error(403, "User Rate Limit Exceeded", "userRateLimitExceeded"))
                .On("users/me/calendarList", 429, Error(429, "Too many"))
                .On("users/me/calendarList", 200, """{"items":[],"nextSyncToken":"s"}""").Do(Calendars()),
            new GExchange("api: server errors are given up after five tries").Token()
                .On("users/me/calendarList", 503, Error(503, "Backend Error", "backendError")).Do(Calendars()),
            new GExchange("api: 403 for anything but a rate limit isn't retried").Token()
                .On("users/me/calendarList", 403, Error(403, "Forbidden", "forbidden")).Do(Calendars()),
            new GExchange("api: 400 isn't retried").Token()
                .On("users/me/calendarList", 400, Error(400, "Bad Request", "invalid")).Do(Calendars()),
            new GExchange("api: an error that isn't JSON").Token()
                .On("users/me/calendarList", 502, "<html>Bad gateway</html>")
                .On("users/me/calendarList", 404, "Not here").Do(Calendars()),
            new GExchange("api: error details of other shapes").Token()
                .On("users/me/calendarList", 404, """{"error":{"message":5,"errors":[]}}""")
                .Do(Calendars()),
            new GExchange("api: an error with an empty reason list and no message").Token()
                .On("users/me/calendarList", 409, """{"error":{"errors":[{"domain":"x"}]}}""").Do(Calendars()),
            new GExchange("api: an error object that isn't an object").Token()
                .On("users/me/calendarList", 418, """{"error":"teapot"}""").Do(Calendars()),
            new GExchange("token: invalid_grant means signing in again")
                .On("oauth2.googleapis.com/token", 400, """{"error":"invalid_grant","error_description":"Token has been expired or revoked."}""").Do(Calendars()),
            new GExchange("token: unauthorized_client means signing in again")
                .On("oauth2.googleapis.com/token", 401, """{"error":"unauthorized_client"}""").Do(Calendars()),
            new GExchange("token: invalid_client means signing in again")
                .On("oauth2.googleapis.com/token", 401, """{"error":"invalid_client"}""").Do(Calendars()),
            new GExchange("token: other errors are OAuth errors")
                .On("oauth2.googleapis.com/token", 500, """{"error":"internal_failure"}""").Do(Calendars()),
            new GExchange("token: an error page that isn't JSON")
                .On("oauth2.googleapis.com/token", 503, "Service Unavailable").Do(Calendars()),
            new GExchange("token: an error that isn't text")
                .On("oauth2.googleapis.com/token", 400, """{"error":{"code":5}}""").Do(Calendars()),
            new GExchange("token: kept until two minutes before it expires").Token()
                .On("oauth2.googleapis.com/token", 200, """{"access_token":"access-2","expires_in":3599}""")
                .On("users/me/calendarList", 200, """{"items":[],"nextSyncToken":"s"}""")
                .Do(Calendars())
                .Do(GOp("advance", ("seconds", 3478)))
                .Do(Calendars())
                .Do(GOp("advance", ("seconds", 1)))
                .Do(Calendars()),
            new GExchange("token: without a lifetime it lasts an hour")
                .On("oauth2.googleapis.com/token", 200, """{"access_token":"access-1"}""")
                .On("oauth2.googleapis.com/token", 200, """{"access_token":"access-2","expires_in":60}""")
                .On("users/me/calendarList", 200, """{"items":[],"nextSyncToken":"s"}""")
                .Do(Calendars())
                .Do(GOp("advance", ("seconds", 3479)))
                .Do(Calendars())
                .Do(GOp("advance", ("seconds", 1)))
                .Do(Calendars())
                .Do(Calendars()),
            new GExchange("token: a lifetime that isn't a number")
                .On("oauth2.googleapis.com/token", 200, """{"access_token":"access-1","expires_in":"3599"}""").Do(Calendars()),
            new GExchange("token: an access token that is null")
                .On("oauth2.googleapis.com/token", 200, """{"access_token":null,"expires_in":3599}""")
                .On("users/me/calendarList", 200, """{"items":[],"nextSyncToken":"s"}""").Do(Calendars()),
            new GExchange("token: no access token")
                .On("oauth2.googleapis.com/token", 200, """{"expires_in":3599}""").Do(Calendars()),
            new GExchange("token: an answer that isn't JSON")
                .On("oauth2.googleapis.com/token", 200, "ok").Do(Calendars()),

            // Google's own expansion.
            new GExchange("occurrences: the instances, cancelled ones dropped, paged").Token()
                .On("pageToken=n2", 200, """{"items":[{"id":"series_20261126T080000Z","recurringEventId":"series","start":{"dateTime":"2026-11-26T09:00:00+01:00"},"originalStartTime":{"dateTime":"2026-11-26T09:00:00+01:00"}}]}""")
                .On("/instances?", 200, """{"items":[{"id":"series_20261112T080000Z","status":"cancelled"},{"id":"series_20261119T080000Z","recurringEventId":"series","start":{"dateTime":"2026-11-19T09:00:00+01:00"}}],"nextPageToken":"n2"}""")
                .Do(GOp("occurrences", ("calendar", GCalendar), ("series", "series"),
                        ("from", "2026-11-01T00:00:00.9+01:00"), ("to", "2026-12-01T00:00:00-05:00"))),
            new GExchange("occurrences: an unreadable occurrence fails the call").Token()
                .On("/instances?", 200, """{"items":[{"id":"x"}]}""")
                .Do(GOp("occurrences", ("calendar", GCalendar), ("series", "a/b c"), ("from", "2026-11-01T00:00:00Z"), ("to", "2026-12-01T00:00:00Z"))),
            new GExchange("expanded: single events in a window").Token()
                .On("singleEvents=true", 200, """{"items":[{"id":"a","start":{"date":"2026-11-06"}},{"id":"b","status":"cancelled"}]}""")
                .Do(GOp("expanded", ("calendar", "team@group.calendar.google.com"), ("from", "2026-11-01T00:00:00Z"), ("to", "2026-11-08T00:00:00Z"))),

            // Revoking.
            new GExchange("revoke: done").On("oauth2.googleapis.com/revoke", 200, "").Do(GOp("revoke")),
            new GExchange("revoke: a token Google already dropped counts as done").On("oauth2.googleapis.com/revoke", 400, """{"error":"invalid_token"}""").Do(GOp("revoke")),
            new GExchange("revoke: other failures").On("oauth2.googleapis.com/revoke", 503, "").Do(GOp("revoke")),

            // Creating.
            new GExchange("create: posts the event and asks for a Meet link").Token()
                .On("/events?sendUpdates", 200, Echo("new-id", "Planning"))
                .Do(GOp("create", ("calendar", GCalendar), ("notify", true), ("edit", new JsonObject
                {
                    ["summary"] = "Planning",
                    ["start"] = GAt("2026-11-20T15:00:00+01:00"), ["end"] = GAt("2026-11-20T16:00:00+01:00"),
                    ["guests"] = new JsonArray(new JsonObject { ["email"] = "anna@example.com" }, new JsonObject { ["email"] = "bob@example.com", ["optional"] = true }),
                    ["meet"] = true,
                }))),
            new GExchange("create: all-day, guests not notified, the answer as Google wrote it").Token()
                .On("/events?sendUpdates", 200, """{ "id" : "day", "start" : { "date" : "2026-11-20" }, "summary": "Café" }""")
                .Do(GOp("create", ("calendar", "team@group.calendar.google.com"), ("notify", false),
                        ("edit", new JsonObject { ["summary"] = "Café", ["start"] = GDay("2026-11-20"), ["end"] = GDay("2026-11-21") }))),
            new GExchange("create: a server error isn't repeated").Token()
                .On("/events?sendUpdates", 500, Error(500, "Backend Error"))
                .Do(GOp("create", ("calendar", GCalendar), ("notify", true), ("edit", new JsonObject { ["summary"] = "x" }))),
            new GExchange("create: a rate limit is repeated").Token()
                .On("/events?sendUpdates", 429, Error(429, "Slow down"))
                .On("/events?sendUpdates", 200, Echo("new-id"))
                .Do(GOp("create", ("calendar", GCalendar), ("notify", true), ("edit", new JsonObject { ["summary"] = "x" }))),
            new GExchange("create: an answer without an ID").Token()
                .On("/events?sendUpdates", 200, """{"summary":"x"}""")
                .Do(GOp("create", ("calendar", GCalendar), ("notify", true), ("edit", new JsonObject { ["summary"] = "x" }))),
            new GExchange("create: an empty answer").Token()
                .On("/events?sendUpdates", 200, NoBody)
                .Do(GOp("create", ("calendar", GCalendar), ("notify", true), ("edit", new JsonObject { ["summary"] = "x" }))),

            // Changing.
            new GExchange("update: a one-off sends only what changed").Token()
                .On("events/lunch?", 200, Echo("lunch", "Late lunch"))
                .Do(GOp("update", ("target", GLunch()), ("scope", "ThisEvent"), ("notify", false), ("edit", new JsonObject { ["summary"] = "Late lunch" }))),
            new GExchange("update: a server error on a patch is repeated").Token()
                .On("events/lunch?", 500, Error(500, "Backend Error"))
                .On("events/lunch?", 200, Echo("lunch", "Late lunch"))
                .Do(GOp("update", ("target", GLunch()), ("scope", "AllEvents"), ("notify", true), ("edit", new JsonObject { ["summary"] = "Late lunch" }))),
            new GExchange("update: new guests keep answers, the user and rooms").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, GOneOff)
                .Do(GOp("update", ("target", GLunch()), ("scope", "ThisEvent"), ("notify", true), ("edit", new JsonObject
                {
                    ["guests"] = new JsonArray(new JsonObject { ["email"] = "anna@example.com" }, new JsonObject { ["email"] = "carol@example.com", ["optional"] = true }),
                }))),
            new GExchange("update: a Meet link for an event that has one already").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, """{"id":"lunch","start":{"date":"2026-11-10"},"conferenceData":{"conferenceId":"abc"}}""")
                .Do(GOp("update", ("target", GLunch()), ("scope", "ThisEvent"), ("notify", true), ("edit", new JsonObject { ["meet"] = true }))),
            new GExchange("update: a Meet link for an event without one").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, GOneOff)
                .Do(GOp("update", ("target", GLunch()), ("scope", "ThisEvent"), ("notify", true), ("edit", new JsonObject { ["meet"] = true }))),
            new GExchange("update: one occurrence of a series").Token()
                .On("events/series_20261119T080000Z?", 200, Echo("series_20261119T080000Z"))
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "ThisEvent"), ("notify", true), ("edit", new JsonObject { ["summary"] = "Just this one" }))),
            new GExchange("update: moving all events shifts the series by as much").Token()
                .On("events/series?", 200, Echo("series"))
                .On("events/series", 200, GSeries)
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "AllEvents"), ("notify", true), ("edit", new JsonObject
                {
                    ["start"] = GAt("2026-11-20T10:00:00+01:00"), ["end"] = GAt("2026-11-20T11:00:00+01:00"),
                }))),
            new GExchange("update: this and following from the first occurrence changes the series").Token()
                .On("events/series?", 200, Echo("series"))
                .On("events/series", 200, GSeries)
                .Do(GOp("update", ("target", GTarget(GSeries, GAt("2026-11-05T09:00:00+01:00"), GAt("2026-11-05T09:00:00+01:00"), GAt("2026-11-05T09:30:00+01:00"))),
                        ("scope", "ThisAndFollowing"), ("notify", false), ("edit", new JsonObject { ["summary"] = "All of them" }))),
            new GExchange("update: this and following ends the series and starts a new one").Token()
                .On("events/series?", 200, Echo("series"))
                .On("events/series", 200, GSeries)
                .On("/events?sendUpdates", 200, Echo("continuation", "Renamed"))
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "ThisAndFollowing"), ("notify", true), ("edit", new JsonObject { ["summary"] = "Renamed" }))),
            new GExchange("update: this and following with new times and a new rule").Token()
                .On("events/series?", 200, Echo("series"))
                .On("events/series", 200, GSeries)
                .On("/events?sendUpdates", 200, Echo("continuation"))
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "ThisAndFollowing"), ("notify", true), ("edit", new JsonObject
                {
                    ["start"] = GAt("2026-11-19T16:00:00+01:00", null), ["end"] = GAt("2026-11-19T17:00:00+01:00", null),
                    ["recurrence"] = GStrings(["RRULE:FREQ=DAILY;COUNT=3"]),
                }))),
            new GExchange("update: this and following leaves the series alone when the new one fails").Token()
                .On("events/series?", 200, Echo("series"))
                .On("events/series", 200, GSeries)
                .On("/events?sendUpdates", 400, Error(400, "Invalid"))
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "ThisAndFollowing"), ("notify", true), ("edit", new JsonObject { ["summary"] = "Renamed" }))),
            new GExchange("update: this and following removes the new series when ending the old one is refused").Token()
                .On("events/series?", 403, Error(403, "Forbidden"))
                .On("events/series", 200, GSeries)
                .On("/events?sendUpdates", 200, Echo("continuation", "Renamed"))
                .On("events/continuation?", 204, NoBody)
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "ThisAndFollowing"), ("notify", true), ("edit", new JsonObject { ["summary"] = "Renamed" }))),
            new GExchange("update: this and following, and removing the new series fails too").Token()
                .On("events/series?", 404, Error(404, "Not Found"))
                .On("events/series", 200, GSeries)
                .On("/events?sendUpdates", 200, Echo("continuation", "Renamed"))
                .On("events/continuation?", 500, Error(500, "Backend Error"))
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "ThisAndFollowing"), ("notify", false), ("edit", new JsonObject { ["summary"] = "Renamed" }))),
            new GExchange("update: this and following keeps the new series when ending the old one may have worked").Token()
                .On("events/series?", 500, Error(500, "Backend error"))
                .On("events/series", 200, GSeries)
                .On("/events?sendUpdates", 200, Echo("continuation", "Renamed"))
                .On("events/continuation?", 204, NoBody)
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "ThisAndFollowing"), ("notify", true), ("edit", new JsonObject { ["summary"] = "Renamed" }))),
            new GExchange("update: this and following from a moved occurrence continues from its slot").Token()
                .On("events/series?", 200, Echo("series"))
                .On("events/series", 200, GSeries)
                .On("/events?sendUpdates", 200, Echo("continuation"))
                .Do(GOp("update", ("target", GMovedOccurrence()), ("scope", "ThisAndFollowing"), ("notify", false), ("edit", new JsonObject { ["location"] = "Room 2" }))),
            new GExchange("update: the series is gone").Token()
                .On("events/series", 410, Error(410, "Resource has been deleted"))
                .Do(GOp("update", ("target", GThirdOccurrence()), ("scope", "AllEvents"), ("notify", true), ("edit", new JsonObject { ["summary"] = "x" }))),

            // Deleting.
            new GExchange("delete: a one-off").Token()
                .On("events/lunch?", 204, NoBody)
                .Do(GOp("delete", ("target", GLunch()), ("scope", "AllEvents"), ("notify", false))),
            new GExchange("delete: an occurrence leaves a cancelled exception").Token()
                .On("events/series_20261119T080000Z?", 204, NoBody)
                .Do(GOp("delete", ("target", GThirdOccurrence()), ("scope", "ThisEvent"), ("notify", true))),
            new GExchange("delete: a moved occurrence leaves a cancelled exception at its original time").Token()
                .On("events/series_20261119T080000Z?", 204, NoBody)
                .Do(GOp("delete", ("target", GMovedOccurrence()), ("scope", "ThisEvent"), ("notify", true))),
            new GExchange("delete: an all-day occurrence").Token()
                .On("events/birthday_20270314?", 204, NoBody)
                .Do(GOp("delete", ("target", GTarget(GAllDaySeries, GDay("2027-03-14"), GDay("2027-03-14"), GDay("2027-03-15"))), ("scope", "ThisEvent"), ("notify", true))),
            new GExchange("delete: all events deletes the series").Token()
                .On("events/series?", 204, NoBody)
                .On("events/series", 200, GSeries)
                .Do(GOp("delete", ("target", GThirdOccurrence()), ("scope", "AllEvents"), ("notify", true))),
            new GExchange("delete: this and following from the first occurrence deletes the series").Token()
                .On("events/series?", 204, NoBody)
                .On("events/series", 200, GSeries)
                .Do(GOp("delete", ("target", GTarget(GSeries, GAt("2026-11-05T09:00:00+01:00"), GAt("2026-11-05T09:00:00+01:00"), GAt("2026-11-05T09:30:00+01:00"))),
                        ("scope", "ThisAndFollowing"), ("notify", false))),
            new GExchange("delete: this and following ends the series early").Token()
                .On("events/series?", 200, Echo("series"))
                .On("events/series", 200, GSeries)
                .Do(GOp("delete", ("target", GThirdOccurrence()), ("scope", "ThisAndFollowing"), ("notify", true))),
            new GExchange("delete: an answer with content").Token()
                .On("events/lunch?", 200, """{"id":"lunch"}""")
                .Do(GOp("delete", ("target", GLunch()), ("scope", "ThisEvent"), ("notify", true))),
            new GExchange("delete: an empty answer labelled with a character set Dayflower doesn't read").Token()
                .OnLabelled("events/lunch?", 204, "", "text/plain; charset=windows-1252")
                .Do(GOp("delete", ("target", GLunch()), ("scope", "ThisEvent"), ("notify", true))),
            new GExchange("delete: Google says it's gone").Token()
                .On("events/lunch?", 410, Error(410, "Resource has been deleted"))
                .Do(GOp("delete", ("target", GLunch()), ("scope", "ThisEvent"), ("notify", true))),

            // Answering.
            new GExchange("respond: only the user's own answer changes").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, GOneOff.Replace("\"self\":true,\"organizer\":true,\"responseStatus\":\"accepted\"", "\"self\":true,\"responseStatus\":\"needsAction\",\"comment\":\"old\",\"additionalGuests\":1", StringComparison.Ordinal))
                .Do(GOp("respond", ("target", GLunch()), ("scope", "ThisEvent"), ("response", "Tentative"), ("comment", "Running late, \"sorry\" é"))),
            new GExchange("respond: no comment removes the old one, all events answer the series").Token()
                .On("events/series?", 200, Echo("series"))
                .On("events/series", 200, """{"id":"series","attendees":[{"email":"me@example.com","self":true,"responseStatus":"accepted","comment":"x"},{"email":"b@example.com"}]}""")
                .Do(GOp("respond", ("target", GThirdOccurrence()), ("scope", "AllEvents"), ("response", "Declined"), ("comment", ""))),
            new GExchange("respond: one occurrence, needs action").Token()
                .On("events/series_20261119T080000Z?", 200, Echo("series_20261119T080000Z"))
                .On("events/series_20261119T080000Z", 200, """{"id":"series_20261119T080000Z","attendees":[{"email":"me@example.com","self":true}]}""")
                .Do(GOp("respond", ("target", GThirdOccurrence()), ("scope", "ThisEvent"), ("response", "NeedsAction"), ("comment", null))),
            new GExchange("respond: the user's own answer with a property twice").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, """{"id":"lunch","attendees":[{"email":"me@example.com","self":true,"comment":"a","comment":"b"}]}""")
                .Do(GOp("respond", ("target", GLunch()), ("scope", "ThisEvent"), ("response", "Accepted"), ("comment", "ok"))),
            new GExchange("respond: another guest that isn't an object").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, """{"id":"lunch","attendees":[{"email":"me@example.com","self":true},"b@example.com"]}""")
                .Do(GOp("respond", ("target", GLunch()), ("scope", "ThisEvent"), ("response", "Accepted"), ("comment", "ok"))),
            new GExchange("respond: another guest that is null").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, """{"id":"lunch","attendees":[{"email":"me@example.com","self":true},null]}""")
                .Do(GOp("respond", ("target", GLunch()), ("scope", "ThisEvent"), ("response", "Accepted"), ("comment", "ok"))),
            new GExchange("respond: another guest with a property twice").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, """{"id":"lunch","attendees":[{"email":"me@example.com","self":true},{"email":"b@example.com","email":"c@example.com","n":1.50,"n":2}]}""")
                .Do(GOp("respond", ("target", GLunch()), ("scope", "ThisEvent"), ("response", "Accepted"), ("comment", "ok"))),
            new GExchange("respond: accepted, an event without guests").Token()
                .On("events/lunch?", 200, Echo("lunch"))
                .On("events/lunch", 200, """{"id":"lunch"}""")
                .Do(GOp("respond", ("target", GLunch()), ("scope", "ThisAndFollowing"), ("response", "Accepted"), ("comment", "ok"))),

            // Free/busy.
            new GExchange("free/busy: busy times and calendars that can't be seen").Token()
                .On("/freeBusy", 200, """
                    {"kind":"calendar#freeBusy","calendars":{
                      "anna@example.com":{"busy":[{"start":"2026-11-20T08:00:00Z","end":"2026-11-20T09:00:00Z"},{"start":"2026-11-20T10:00:00.5+01:00","end":"2026-11-20T11:00:00+01:00"}]},
                      "bob@example.com":{"errors":[{"domain":"calendar","reason":"notFound"}],"busy":[]},
                      "carol@example.com":{"errors":[]},
                      "ANNA@example.com":{"busy":[]}}}
                    """)
                .Do(GOp("free_busy", ("emails", GStrings(["anna@example.com", "bob@example.com", "carol@example.com"])),
                        ("from", "2026-11-20T00:00:00+01:00"), ("to", "2026-11-21T00:00:00.25+01:00"))),
            new GExchange("free/busy: calendars that aren't an object").Token()
                .On("/freeBusy", 200, """{"calendars":[]}""")
                .Do(GOp("free_busy", ("emails", new JsonArray()), ("from", "2026-11-20T00:00:00Z"), ("to", "2026-11-21T00:00:00Z"))),
            new GExchange("free/busy: no calendars in the answer").Token()
                .On("/freeBusy", 200, "{}")
                .Do(GOp("free_busy", ("emails", new JsonArray()), ("from", "2026-11-20T00:00:00Z"), ("to", "2026-11-21T00:00:00Z"))),
            new GExchange("free/busy: a rate limit is repeated, a server error isn't").Token()
                .On("/freeBusy", 403, Error(403, "Rate", "rateLimitExceeded"))
                .On("/freeBusy", 500, Error(500, "Backend"))
                .Do(GOp("free_busy", ("emails", GStrings(["anna@example.com"])), ("from", "2026-11-20T00:00:00Z"), ("to", "2026-11-21T00:00:00Z"))),
        };

        return all.Select(GRunExchange).ToList();
    }

    private static JsonObject GRunExchange(GExchange exchange)
    {
        var http = new GFakeHttp(exchange.Script);
        var client = new HttpClient(http);
        var clock = new GClock();
        var waits = new List<TimeSpan>();
        var oauth = new GoogleOAuthClient(new GoogleOAuthSettings("client-id", "client-secret"), client, clock);
        var tokens = GNew("OAuth.GoogleTokenSource", oauth, "refresh-1", clock);
        Func<TimeSpan, CancellationToken, Task> delay = (wait, _) =>
        {
            waits.Add(wait);
            return Task.CompletedTask;
        };
        var api = GNew("Api.GoogleCalendarApi", client, tokens, NullLogger.Instance, delay);
        var connection = (ICalendarConnection)GNew("GoogleCalendarConnection", GAccount, api, oauth, tokens, NullLogger.Instance);

        var steps = new JsonArray();
        foreach (var op in exchange.Ops)
        {
            int requestsBefore = http.Requests.Count, waitsBefore = waits.Count;
            var step = new JsonObject { ["op"] = op.DeepClone() };
            if ((string)op["op"]! == "advance")
            {
                clock.Now = clock.Now.AddSeconds((int)op["seconds"]!);
                steps.Add(step);
                continue;
            }

            try
            {
                step["result"] = GRunOp(connection, op);
            }
            catch (Exception ex)
            {
                step["throws"] = GShowError(ex);
            }

            step["requests"] = new JsonArray(http.Requests.Skip(requestsBefore).Select(r =>
            {
                var shown = (JsonObject)r.DeepClone();
                if ((string?)shown["body"] is { } body)
                {
                    shown["body"] = GBodyText(body);
                }

                return (JsonNode)shown;
            }).ToArray());
            step["waits"] = new JsonArray(waits.Skip(waitsBefore).Select(wait =>
            {
                // Whole seconds (1, 2, 4 or 8), each with up to a quarter of a second more at random.
                int seconds = (int)wait.TotalSeconds;
                if (wait - TimeSpan.FromSeconds(seconds) >= TimeSpan.FromMilliseconds(250))
                {
                    throw new InvalidOperationException($"{exchange.Name}: unexpected wait {wait}");
                }

                return (JsonNode)seconds;
            }).ToArray());
            steps.Add(step);
        }

        return new JsonObject
        {
            ["name"] = exchange.Name,
            ["script"] = new JsonArray(exchange.Script.Select(s => (JsonNode)new JsonObject
            {
                ["fragment"] = s.Fragment, ["status"] = s.Status, ["body"] = s.Body, ["content_type"] = s.ContentType,
            }).ToArray()),
            ["steps"] = steps,
        };
    }

    private static JsonNode? GRunOp(ICalendarConnection c, JsonObject op)
    {
        DateTimeOffset Moment(string key) => DateTimeOffset.Parse((string)op[key]!, CultureInfo.InvariantCulture);
        EditScope Scope() => Enum.Parse<EditScope>((string)op["scope"]!);
        switch ((string)op["op"]!)
        {
            case "calendar_changes":
            {
                var changes = c.GetCalendarChangesAsync((string?)op["token"], CancellationToken.None).GetAwaiter().GetResult();
                return new JsonObject
                {
                    ["full"] = changes.IsFullSync,
                    ["changed"] = new JsonArray(changes.Changed.Select(r => (JsonNode)ShowCalendar(r)).ToArray()),
                    ["removed"] = GStrings(changes.RemovedIds),
                    ["token"] = changes.NextSyncToken,
                };
            }

            case "event_changes":
            {
                var changes = c.GetEventChangesAsync((string)op["calendar"]!, (string?)op["token"], CancellationToken.None).GetAwaiter().GetResult();
                return new JsonObject
                {
                    ["full"] = changes.IsFullSync,
                    ["changes"] = new JsonArray(changes.Changes.Select(ch => (JsonNode)GShowChange(ch)).ToArray()),
                    ["token"] = changes.NextSyncToken,
                };
            }

            case "occurrences":
                return new JsonArray(c.GetOccurrencesAsync((string)op["calendar"]!, (string)op["series"]!, Moment("from"), Moment("to"), CancellationToken.None)
                    .GetAwaiter().GetResult().Select(e => (JsonNode)GShowEvent(e)).ToArray());

            case "expanded":
                return new JsonArray(c.GetExpandedEventsAsync((string)op["calendar"]!, Moment("from"), Moment("to"), CancellationToken.None)
                    .GetAwaiter().GetResult().Select(e => (JsonNode)GShowEvent(e)).ToArray());

            case "revoke":
                c.RevokeAsync(CancellationToken.None).GetAwaiter().GetResult();
                return "done";

            case "create":
                return GShowChanges(c.CreateEventAsync((string)op["calendar"]!, GEdit(op["edit"]), (bool)op["notify"]!, CancellationToken.None)
                    .GetAwaiter().GetResult());

            case "update":
                return GShowChanges(c.UpdateEventAsync(GTargetOf(op["target"]!), GEdit(op["edit"]), Scope(), (bool)op["notify"]!, CancellationToken.None)
                    .GetAwaiter().GetResult());

            case "delete":
                return GShowChanges(c.DeleteEventAsync(GTargetOf(op["target"]!), Scope(), (bool)op["notify"]!, CancellationToken.None)
                    .GetAwaiter().GetResult());

            case "respond":
                var rsvp = new Rsvp(Enum.Parse<AttendeeResponse>((string)op["response"]!), (string?)op["comment"]);
                return GShowChanges(c.RespondAsync(GTargetOf(op["target"]!), rsvp, Scope(), CancellationToken.None).GetAwaiter().GetResult());

            case "free_busy":
            {
                var emails = op["emails"]!.AsArray().Select(e => (string)e!).ToList();
                var result = c.GetFreeBusyAsync(emails, Moment("from"), Moment("to"), CancellationToken.None).GetAwaiter().GetResult();
                return new JsonArray(result.Select(kv => (JsonNode)new JsonObject
                {
                    ["email"] = kv.Key,
                    ["busy"] = new JsonArray(kv.Value.Busy.Select(b => (JsonNode)new JsonArray(GUtc(b.Start), GUtc(b.End))).ToArray()),
                    ["unknown"] = kv.Value.IsUnknown,
                }).ToArray());
            }

            default:
                throw new ArgumentException("Unknown op " + op["op"]);
        }
    }

    private static JsonArray GShowChanges(IEnumerable<EventChange> changes) => new(changes.Select(c => (JsonNode)GShowChange(c)).ToArray());

    // ---- OAuth ---------------------------------------------------------------------------------------------------

    private static List<JsonObject> GoogleOAuth()
    {
        var cases = new List<JsonObject>();
        var settings = new GoogleOAuthSettings("client-id.apps.example", "client-secret");
        var oauth = new GoogleOAuthClient(settings, new HttpClient(), TimeProvider.System);

        void Url(string name, string redirect, string challenge, string state, string? hint) => cases.Add(new JsonObject
        {
            ["name"] = name, ["kind"] = "authorization_url", ["redirect"] = redirect, ["challenge"] = challenge, ["state"] = state, ["hint"] = hint,
            ["url"] = ((Uri)GCallOn(oauth, "BuildAuthorizationUri", new Uri(redirect), challenge, state, hint)!).AbsoluteUri,
        });

        void Challenge(string verifier) => cases.Add(new JsonObject
        {
            ["name"] = "challenge of " + verifier, ["kind"] = "challenge", ["verifier"] = verifier,
            ["challenge"] = (string)GCall("OAuth.Pkce", "Challenge", verifier)!,
        });

        void IdToken(string name, string token)
        {
            var shown = new JsonObject { ["name"] = name, ["kind"] = "id_token", ["token"] = token };
            try
            {
                object claims = GCall("OAuth.GoogleOAuthClient", "ParseIdToken", token)!;
                string? Prop(string p) => (string?)claims.GetType().GetProperty(p)!.GetValue(claims);
                shown["result"] = new JsonObject { ["subject"] = Prop("Subject"), ["email"] = Prop("Email"), ["name"] = Prop("Name") };
            }
            catch (Exception ex)
            {
                shown["throws"] = GShowError(ex);
            }

            cases.Add(shown);
        }

        void Scopes(string name, params string[] granted) => cases.Add(new JsonObject
        {
            ["name"] = name, ["kind"] = "missing_scopes", ["granted"] = GStrings(granted),
            ["missing"] = GStrings((IReadOnlyList<string>)GCall("OAuth.GoogleOAuthClient", "MissingScopes", (IEnumerable<string>)granted)!),
        });

        void Callback(string line)
        {
            var parsed = (IReadOnlyDictionary<string, string>?)GCall("OAuth.LoopbackReceiver", "ParseCallback", line);
            cases.Add(new JsonObject
            {
                ["name"] = "callback " + line, ["kind"] = "callback", ["line"] = line,
                ["result"] = parsed is null ? null : new JsonArray(parsed.Select(kv => (JsonNode)new JsonArray(kv.Key, kv.Value)).ToArray()),
            });
        }

        static string Jwt(string payload) =>
            "eyJhbGciOiJSUzI1NiJ9." + Convert.ToBase64String(Encoding.UTF8.GetBytes(payload)).TrimEnd('=').Replace('+', '-').Replace('/', '_') + ".sig";

        Url("without a hint", "http://127.0.0.1:50123/", "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM", "s-1_x", null);
        Url("with a hint that needs escaping", "http://127.0.0.1:1/", "c", "st", "Zoë+test@example.com");
        Url("an empty hint is none", "http://127.0.0.1:65535/", "c", "st", "");
        Challenge("dBjftJeZ4CVP-1qJ0bW7l8xA3QnDGZ2xXkn7iYzbE2w");
        Challenge("dBjftJeZ4CVP-1qJ0bW7l8xA3QnDGZ2xXkn7iYzbE2w".Replace('-', '_'));
        Challenge("a");
        Challenge("");
        Challenge("Ünïcödé");

        IdToken("full claims", Jwt("""{"sub":"1234567890","email":"zoe@example.com","name":"Zoë Example","email_verified":true}"""));
        IdToken("no name", Jwt("""{"sub":"1","email":"a@example.com"}"""));
        IdToken("no email", Jwt("""{"sub":"1"}"""));
        IdToken("a name that isn't text", Jwt("""{"sub":"1","email":"a@example.com","name":5}"""));
        IdToken("padding lengths", Jwt("""{"sub":"12","email":"ab@example.com"}"""));
        IdToken("padding lengths 2", Jwt("""{"sub":"123","email":"abc@example.com"}"""));
        IdToken("only two parts", Jwt("""{"sub":"1"}""")[..^4]);
        IdToken("one part", "abc");
        IdToken("no subject", Jwt("""{"email":"a@example.com"}"""));
        IdToken("a subject that isn't text", Jwt("""{"sub":1}"""));
        IdToken("a payload that isn't Base64", "a.!!!.c");
        IdToken("a payload that isn't JSON", "a." + Convert.ToBase64String(Encoding.UTF8.GetBytes("not json")).TrimEnd('=') + ".c");
        IdToken("standard Base64 letters", "a.eyJzdWIiOiI/Pz4+In0.c");
        IdToken("unused bits at the end", "a.eyJzdWIiOiIxIn1.c");
        IdToken("a broken property name nobody reads", Jwt("""{"sub":"1","x\ud800":1}"""));
        IdToken("a subject that is null", Jwt("""{"sub":null,"email":"a@example.com"}"""));

        Scopes("everything", "openid", "email", "profile", GoogleOAuthSettings.CalendarListReadOnlyScope, GoogleOAuthSettings.EventsScope, GoogleOAuthSettings.EventsFreeBusyScope);
        Scopes("no free/busy is fine", GoogleOAuthSettings.CalendarListReadOnlyScope, GoogleOAuthSettings.EventsScope);
        Scopes("no events", "openid", GoogleOAuthSettings.CalendarListReadOnlyScope);
        Scopes("nothing");
        Scopes("other case doesn't count", GoogleOAuthSettings.CalendarListReadOnlyScope.ToUpperInvariant(), GoogleOAuthSettings.EventsScope);

        foreach (var line in new[]
                 {
                     "GET /?code=4%2F0Ab&scope=email%20openid&state=xyz HTTP/1.1",
                     "GET /?error=access_denied&state=xyz HTTP/1.1",
                     "GET /?a=1+2&b=&c&=d&a=3 HTTP/1.1",
                     "GET /?%E2%82%AC=%zz&x=%C3%A9 HTTP/1.1",
                     "GET / HTTP/1.1",
                     "GET /? HTTP/1.1",
                     "GET /?code=a?b=c HTTP/1.1",
                     "GET /favicon.ico HTTP/1.1",
                     "GET /callback?code=x HTTP/1.1",
                     "POST /?code=x HTTP/1.1",
                     "get /?code=x HTTP/1.1",
                     "GET",
                     "",
                     "GET /?code=x",
                     "GET  /?code=x HTTP/1.1",
                 })
        {
            Callback(line);
        }

        cases.AddRange(GoogleSignIns());
        return cases;
    }

    // ---- Sign-in through the real loopback receiver ------------------------------------------------------------

    private static readonly string FullScope = string.Join(' ', GoogleOAuthSettings.Scopes);

    private static string SignInTokenAnswer(string? scope = null, string? refresh = "refresh-9", string? idToken = "default") =>
        new JsonObject
        {
            ["access_token"] = "access-9",
            ["expires_in"] = 3599,
            ["scope"] = scope ?? FullScope,
            ["refresh_token"] = refresh,
            ["id_token"] = idToken == "default"
                ? "eyJhbGciOiJSUzI1NiJ9." + Convert.ToBase64String(Encoding.UTF8.GetBytes("""{"sub":"1234567890","email":"zoe@example.com","name":"Zoë"}""")).TrimEnd('=').Replace('+', '-').Replace('/', '_') + ".sig"
                : idToken,
        }.ToJsonString();

    private static IEnumerable<JsonObject> GoogleSignIns()
    {
        // Each: what the browser sends to the loopback address, one request line after another ({state} is the real
        // state), and Google's answer at the token endpoint.
        yield return GSignIn("sign-in: the code is exchanged", null, ["GET /favicon.ico HTTP/1.1", "GET /?code=4%2F0Ab-c&scope=x&state={state} HTTP/1.1"], 200, SignInTokenAnswer());
        yield return GSignIn("sign-in: a code with spaces and plus signs", null, ["GET /?code=4%2F0+a%20b%2Bc&state={state} HTTP/1.1"], 200, SignInTokenAnswer());
        yield return GSignIn("sign-in: again for an account, with its hint", "zoe@example.com", ["GET /?state={state}&code=c HTTP/1.1"], 200, SignInTokenAnswer());
        yield return GSignIn("sign-in: cancelled in the browser", null, ["GET /?error=access_denied&state={state} HTTP/1.1"], 200, SignInTokenAnswer());
        yield return GSignIn("sign-in: another error in the browser", null, ["GET /?error=server_error HTTP/1.1"], 200, SignInTokenAnswer());
        yield return GSignIn("sign-in: a state that doesn't match", null, ["GET /?code=c&state=forged HTTP/1.1"], 200, SignInTokenAnswer());
        yield return GSignIn("sign-in: no state", null, ["GET /?code=c HTTP/1.1"], 200, SignInTokenAnswer());
        yield return GSignIn("sign-in: requests that aren't the answer are turned away",
                             null, ["POST /?code=c&state={state} HTTP/1.1", "GET /?state={state} HTTP/1.1", "GET /x?code=c HTTP/1.1", "GET /?code=c&state={state} HTTP/1.1"], 200, SignInTokenAnswer());
        yield return GSignIn("sign-in: an unticked calendar permission", null, ["GET /?code=c&state={state} HTTP/1.1"], 200,
                             SignInTokenAnswer(scope: "openid email " + GoogleOAuthSettings.EventsScope));
        yield return GSignIn("sign-in: free/busy unticked is fine", null, ["GET /?code=c&state={state} HTTP/1.1"], 200,
                             SignInTokenAnswer(scope: GoogleOAuthSettings.EventsScope + "  " + GoogleOAuthSettings.CalendarListReadOnlyScope));
        yield return GSignIn("sign-in: no refresh token", null, ["GET /?code=c&state={state} HTTP/1.1"], 200, SignInTokenAnswer(refresh: null));
        yield return GSignIn("sign-in: no ID token", null, ["GET /?code=c&state={state} HTTP/1.1"], 200, SignInTokenAnswer(idToken: null));
        yield return GSignIn("sign-in: the code is refused", null, ["GET /?code=c&state={state} HTTP/1.1"], 400, """{"error":"invalid_grant"}""");
        yield return GSignIn("sign-in: a subject that is null", null, ["GET /?code=c&state={state} HTTP/1.1"], 200,
                             SignInTokenAnswer(idToken: "eyJhbGciOiJSUzI1NiJ9." + Convert.ToBase64String(Encoding.UTF8.GetBytes("""{"sub":null,"email":"z@example.com"}""")).TrimEnd('=').Replace('+', '-').Replace('/', '_') + ".sig"));
        yield return GSignIn("sign-in: an access token that is null", null, ["GET /?code=c&state={state} HTTP/1.1"], 200,
                             ((Func<string>)(() => { var a = JsonNode.Parse(SignInTokenAnswer())!; a["access_token"] = null; return a.ToJsonString(); }))());
        yield return GSignIn("sign-in: no scope in the answer", null, ["GET /?code=c&state={state} HTTP/1.1"], 200,
                             """{"access_token":"a","refresh_token":"r","id_token":"x.e30.y"}""");
    }

    private static JsonObject GSignIn(string name, string? hint, string[] browser, int tokenStatus, string tokenAnswer)
    {
        var http = new GFakeHttp([("oauth2.googleapis.com/token", tokenStatus, tokenAnswer, null)]);
        var oauth = new GoogleOAuthClient(new GoogleOAuthSettings("client-id", "client-secret"), new HttpClient(http), new GClock());
        string? authUrl = null;
        var pages = new List<string>();
        Task? browserTask = null;

        Task OpenBrowser(Uri uri)
        {
            authUrl = uri.AbsoluteUri;
            var query = uri.Query.TrimStart('?').Split('&').Select(p => p.Split('=', 2)).ToDictionary(p => p[0], p => Uri.UnescapeDataString(p[1]));
            var redirect = new Uri(query["redirect_uri"]);
            browserTask = Task.Run(async () =>
            {
                foreach (var line in browser)
                {
                    using var tcp = new TcpClient();
                    await tcp.ConnectAsync(IPAddress.Loopback, redirect.Port);
                    await using var stream = tcp.GetStream();
                    byte[] request = Encoding.ASCII.GetBytes(line.Replace("{state}", query["state"], StringComparison.Ordinal) + "\r\nHost: 127.0.0.1\r\n\r\n");
                    await stream.WriteAsync(request);
                    using var reader = new MemoryStream();
                    await stream.CopyToAsync(reader);
                    pages.Add(Encoding.UTF8.GetString(reader.ToArray()));
                }
            });
            return Task.CompletedTask;
        }

        var shown = new JsonObject { ["name"] = name, ["kind"] = "sign_in", ["hint"] = hint, ["browser"] = GStrings(browser), ["token_status"] = tokenStatus, ["token_answer"] = tokenAnswer };
        try
        {
            using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(20));
            var signIn = oauth.SignInAsync(OpenBrowser, hint, timeout.Token).GetAwaiter().GetResult();
            shown["result"] = new JsonObject
            {
                ["subject"] = signIn.Subject, ["email"] = signIn.Email, ["name"] = signIn.Name, ["refresh_token"] = signIn.RefreshToken,
                ["access_token"] = signIn.AccessToken.Value, ["expires"] = GUtc(signIn.AccessToken.ExpiresUtc), ["granted"] = GStrings(signIn.GrantedScopes),
            };
        }
        catch (Exception ex)
        {
            shown["throws"] = GShowError(ex);
        }

        browserTask?.Wait(TimeSpan.FromSeconds(20));

        // The random parts, checked and named: the port, the state, the verifier and its challenge.
        var auth = new Uri(authUrl!);
        var parts = auth.Query.TrimStart('?').Split('&').Select(p => p.Split('=', 2)).ToDictionary(p => p[0], p => Uri.UnescapeDataString(p[1]));
        int port = new Uri(parts["redirect_uri"]).Port;
        string state = parts["state"], challenge = parts["code_challenge"];
        var tokenRequest = http.Requests.SingleOrDefault();
        string? verifier = null;
        if (tokenRequest is not null)
        {
            verifier = ((string)tokenRequest["body"]!).Split('&').Select(p => p.Split('=', 2)).Single(p => p[0] == "code_verifier")[1];
            string expected = Convert.ToBase64String(SHA256.HashData(Encoding.ASCII.GetBytes(verifier))).TrimEnd('=').Replace('+', '-').Replace('/', '_');
            if (expected != challenge)
            {
                throw new InvalidOperationException($"{name}: the challenge isn't the verifier's");
            }
        }

        foreach (string random in verifier is null ? new[] { state } : new[] { state, verifier })
        {
            if (!Regex.IsMatch(random, "^[A-Za-z0-9_-]{43}$"))
            {
                throw new InvalidOperationException($"{name}: {random} isn't 32 random bytes in URL-safe Base64");
            }
        }

        string Named(string text) => text
            .Replace(state, "<state>", StringComparison.Ordinal)
            .Replace(challenge, "<challenge>", StringComparison.Ordinal)
            .Replace(verifier ?? "<none>", "<verifier>", StringComparison.Ordinal)
            .Replace($"127.0.0.1:{port}", "127.0.0.1:<port>", StringComparison.Ordinal)
            .Replace($"127.0.0.1%3A{port}", "127.0.0.1%3A<port>", StringComparison.Ordinal);

        shown["authorization_url"] = Named(authUrl!);
        shown["pages"] = GStrings(pages);
        shown["requests"] = new JsonArray(http.Requests.Select(r =>
        {
            var copy = (JsonObject)r.DeepClone();
            copy["body"] = Named((string)copy["body"]!);
            return (JsonNode)copy;
        }).ToArray());
        return shown;
    }
}
