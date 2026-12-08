// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using Dayflower.Core.Model;
using Dayflower.Core.Providers;
using Dayflower.Core.Security;
using Dayflower.Core.Storage;
using Dayflower.Core.Sync;
using Microsoft.Extensions.Logging.Abstractions;

/// <summary>
/// The golden file for the sync engine (Dayflower.Core.Sync): the real SyncEngine run against scripted stand-ins for
/// the cache, the providers and their connections, the secret protector and the clock. Each step records every call
/// the engine made, in order, with its arguments and what the stand-in answered or threw, and the step's result: the
/// report, or the exception that escaped. The Rust test answers the same calls with the recorded answers and compares
/// the calls and results (docs/RUST-PORT.md, section 8, 2026-12-08).
/// </summary>
/// <remarks>
/// Calls are written as text: <c>store.apply_event_changes google:1 team full=true changes=[team-event,-gone]
/// next=team-1</c>, a removed event with a leading "-" and a missing token as "-". A stand-in throws
/// <see cref="StoreFailure"/> for the cache, <see cref="CryptographicException"/> for the protector, and the
/// providers' own exceptions for a connection, marked <c>cancelled</c> where it cancelled the sync's token first.
/// </remarks>
internal static partial class Corpus
{
    private const string SyncAccount = "google:1";

    private static void RecordSync(string folder)
    {
        var cases = new List<JsonObject>();

        void Add(string name, Action<SyncWorld>? setUp, params SyncStep[] steps)
        {
            var world = new SyncWorld();
            setUp?.Invoke(world);
            var recorded = new JsonArray();
            foreach (var step in steps)
            {
                step.Before?.Invoke(world);
                world.Calls = new JsonArray();
                var result = world.Run(step.Action);
                recorded.Add(new JsonObject { ["action"] = step.Action, ["calls"] = world.Calls, ["result"] = result });
            }

            cases.Add(new JsonObject
            {
                ["name"] = name,
                ["providers"] = new JsonArray(world.Providers.Select(p => (JsonNode)p.Id).ToArray()),
                ["steps"] = recorded,
            });
        }

        SyncStep All(Action<SyncWorld>? before = null) => new("sync_all", before);
        SyncStep One(string account, Action<SyncWorld>? before = null) => new("sync_account " + account, before);

        // SyncEngineTests, one case each.
        Add("test: first sync downloads everything and saves the tokens", null, All());
        Add("test: next sync sends the saved tokens", null, All(), All());
        Add("test: expired token triggers a full resync of that calendar", null,
            All(), All(w => w.Connection().ExpiredTokens.Add("team-1")));
        Add("test: calendar whose token keeps expiring is refreshed at most every six hours", null,
            All(), All(w => w.Connection().ExpiredTokens.Add("team-1")),
            All(w => w.Clock.Advance(TimeSpan.FromHours(1))),
            All(w => w.Clock.Advance(SyncEngine.ExpiredTokenRefreshInterval)));
        Add("test: rejected sign-in marks the account",
            w => w.Fail("connection.calendar_changes google:1 token=-", new AccountSignInRequiredException("invalid_grant")),
            All());
        Add("test: accounts that need sign-in are skipped", w => w.Store.SetState(SyncAccount, AccountState.NeedsSignIn), All());
        Add("test: no connection reports offline and keeps the cache",
            w => w.Fail("connection.calendar_changes google:1 token=-", new HttpRequestException("No route to host")),
            All());
        Add("test: one failing calendar doesn't stop the others",
            w => w.Fail("connection.event_changes google:1 team token=-", new InvalidOperationException("Not Found")),
            All());

        // The calendar list's own token.
        Add("list: an expired list token syncs the whole list", null,
            All(), All(w => w.Connection().ExpiredListTokens.Add("list-1")));
        Add("list: a list token that expires again fails the account", null,
            All(), All(w =>
            {
                w.Connection().ExpiredListTokens.Add("list-1");
                w.Fail("connection.calendar_changes google:1 token=-", new SyncTokenExpiredException("410 Gone"));
            }));
        Add("list: another failure fails the account",
            w => w.Fail("connection.calendar_changes google:1 token=-", new InvalidOperationException("Bad Request")),
            All());
        Add("list: a calendar removed from the list is no longer synced", null,
            All(), All(w => w.Connection().RemovedCalendars.Add("team")));
        Add("list: a calendar added to the list is synced from scratch", null,
            All(), All(w => w.Connection().Calendars.Add("holidays")));

        // A calendar whose token expires.
        Add("token: a calendar whose full sync also reports an expired token fails, and is tried again next time", null,
            All(), All(w =>
            {
                w.Connection().ExpiredTokens.Add("team-1");
                w.Fail("connection.event_changes google:1 team token=-", new SyncTokenExpiredException("410 Gone"));
            }),
            All(w => w.Clock.Advance(TimeSpan.FromMinutes(5))));
        Add("token: a token that keeps expiring is refreshed again after exactly six hours", null,
            All(), All(w => w.Connection().ExpiredTokens.Add("team-1")),
            All(w => w.Clock.Advance(SyncEngine.ExpiredTokenRefreshInterval - TimeSpan.FromSeconds(1))),
            All(w => w.Clock.Advance(TimeSpan.FromSeconds(1))));
        Add("token: the refresh is remembered even when saving it failed", null,
            All(), All(w =>
            {
                w.Connection().ExpiredTokens.Add("team-1");
                w.Fail("store.apply_event_changes google:1 team full=true changes=[team-event] next=team-1", new StoreFailure("disk full"));
            }),
            All(w => w.Clock.Advance(TimeSpan.FromHours(1))));
        Add("token: refreshes are remembered per account and calendar",
            w => w.AddAccount("google:2", "fake", "you@example.com", "other-token"),
            All(), All(w => w.Connection().ExpiredTokens.Add("team-1")),
            All(w =>
            {
                w.Clock.Advance(TimeSpan.FromHours(1));
                w.Connection("google:2").ExpiredTokens.Add("team-1");
            }));
        Add("token: changed and removed events all count",
            w => w.Connection().Events["primary"] = ["a", "b", "-c"],
            All());

        // One calendar's failure that stops the whole account.
        Add("calendar: no connection while syncing a calendar stops the account",
            w => w.Fail("connection.event_changes google:1 team token=-", new HttpRequestException("No route to host")),
            All());
        Add("calendar: a rejected sign-in while syncing a calendar stops the account",
            w => w.Fail("connection.event_changes google:1 team token=-", new AccountSignInRequiredException("invalid_grant")),
            All());
        Add("calendar: a time-out while syncing a calendar stops the account as offline",
            w => w.Fail("connection.event_changes google:1 team token=-", new TaskCanceledException("The request timed out.")),
            All());
        Add("list: a time-out reports offline",
            w => w.Fail("connection.calendar_changes google:1 token=-", new TaskCanceledException("The request timed out.")),
            All());

        // Quitting mid-sync.
        Add("cancel: cancelling during a calendar stops the sync",
            w => w.Fail("connection.event_changes google:1 team token=-", new OperationCanceledException(), cancels: true),
            All());
        Add("cancel: a request cut short by cancelling stops the sync",
            w => w.Fail("connection.calendar_changes google:1 token=-", new TaskCanceledException(), cancels: true),
            All());

        // An answer that arrives after quitting: the cache refuses it, as the real one does once the token is cancelled.
        Add("cancel: events that arrive after quitting aren't saved",
            w => w.CancelAfter("connection.event_changes google:1 team token=-"), All());
        Add("cancel: a calendar list that arrives after quitting isn't saved",
            w => w.CancelAfter("connection.calendar_changes google:1 token=-"), All());
        // Quitting just before each kind of cache call: the cache refuses it, and nothing after it runs.
        Add("cancel: syncing again after quitting reads nothing", null,
            All(w => w.CancelAfter("store.set_account_synced google:1 2026-11-06T12:00:00Z")), All());
        Add("cancel: syncing one account after quitting reads nothing", null,
            All(w => w.CancelAfter("store.set_account_synced google:1 2026-11-06T12:00:00Z")), One(SyncAccount));
        Add("cancel: quitting as a missing sign-in is found doesn't mark the account", w =>
        {
            w.Store.Secrets.Remove(SyncAccount);
            w.CancelAfter("store.account_secret google:1");
        }, All());
        Add("cancel: quitting after connecting reads no list token",
            w => w.CancelAfter("provider.connect fake google:1 refresh-token"), All());
        Add("cancel: quitting after the list is saved reads no calendars",
            w => w.CancelAfter("store.apply_calendar_changes google:1 full=true changed=[primary,team] removed=[] next=list-1"), All());
        Add("cancel: quitting after a calendar is saved reads no next token",
            w => w.CancelAfter("store.apply_event_changes google:1 primary full=true changes=[primary-event] next=primary-1"), All());
        Add("cancel: a calendar failing while quitting stops before the sync time is saved",
            w => w.Fail("connection.event_changes google:1 team token=-", new InvalidOperationException("Not Found"), cancels: true),
            All());
        Add("cancel: no connection while quitting reports offline",
            w => w.Fail("connection.calendar_changes google:1 token=-", new HttpRequestException("No route to host"), cancels: true),
            All());
        Add("cancel: another failure while quitting fails the account",
            w => w.Fail("connection.calendar_changes google:1 token=-", new InvalidOperationException("Bad Request"), cancels: true),
            All());
        Add("cancel: a rejected sign-in while quitting isn't saved",
            w => w.Fail("connection.calendar_changes google:1 token=-", new AccountSignInRequiredException("invalid_grant"), cancels: true),
            All());
        Add("cancel: no connection while quitting in the first of two accounts stops at the second",
            w =>
            {
                w.AddAccount("google:2", "fake", "you@example.com", "other-token");
                w.Fail("connection.calendar_changes google:1 token=-", new HttpRequestException("No route to host"), cancels: true);
            },
            All());

        // The full download after an expired token, failing.
        Add("list: no connection on the whole list after an expired token", null,
            All(), All(w =>
            {
                w.Connection().ExpiredListTokens.Add("list-1");
                w.Fail("connection.calendar_changes google:1 token=-", new HttpRequestException("No route to host"));
            }));
        Add("list: quitting during the whole list after an expired token", null,
            All(), All(w =>
            {
                w.Connection().ExpiredListTokens.Add("list-1");
                w.Fail("connection.calendar_changes google:1 token=-", new OperationCanceledException(), cancels: true);
            }));
        Add("list: an expired token reported for the whole list",
            w => w.Fail("connection.calendar_changes google:1 token=-", new SyncTokenExpiredException("410 Gone")), All());
        Add("token: no connection on every event after an expired token", null,
            All(), All(w =>
            {
                w.Connection().ExpiredTokens.Add("team-1");
                w.Fail("connection.event_changes google:1 team token=-", new HttpRequestException("No route to host"));
            }));
        Add("token: a rejected sign-in on every event after an expired token", null,
            All(), All(w =>
            {
                w.Connection().ExpiredTokens.Add("team-1");
                w.Fail("connection.event_changes google:1 team token=-", new AccountSignInRequiredException("invalid_grant"));
            }));
        Add("token: quitting during every event after an expired token", null,
            All(), All(w =>
            {
                w.Connection().ExpiredTokens.Add("team-1");
                w.Fail("connection.event_changes google:1 team token=-", new OperationCanceledException(), cancels: true);
            }));
        Add("token: an expired token reported for every event",
            w => w.Fail("connection.event_changes google:1 team token=-", new SyncTokenExpiredException("410 Gone")), All());

        // Before connecting.
        Add("account: an unknown provider fails the account", w => w.Store.SetProvider(SyncAccount, "other"), All());
        Add("account: no saved sign-in asks to sign in", w => w.Store.Secrets.Remove(SyncAccount), All());
        Add("account: a sign-in that can't be decrypted stops the sync",
            w => w.Store.Secrets[SyncAccount] = Encoding.UTF8.GetBytes("unreadable"),
            All());
        Add("account: sync_account syncs an account that needs to sign in",
            w => w.Store.SetState(SyncAccount, AccountState.NeedsSignIn),
            One(SyncAccount));
        Add("account: sync_account of an unknown account fails", null, One("google:9"));

        // The cache failing.
        Add("store: reading the accounts fails", w => w.Fail("store.accounts", new StoreFailure("database is locked")), All());
        Add("store: reading a sign-in fails",
            w => w.Fail("store.account_secret google:1", new StoreFailure("database is locked")), All());
        Add("store: marking a missing sign-in fails", w =>
        {
            w.Store.Secrets.Remove(SyncAccount);
            w.Fail("store.set_account_state google:1 NeedsSignIn", new StoreFailure("disk full"));
        }, All());
        Add("store: marking a rejected sign-in fails", w =>
        {
            w.Fail("connection.calendar_changes google:1 token=-", new AccountSignInRequiredException("invalid_grant"));
            w.Fail("store.set_account_state google:1 NeedsSignIn", new StoreFailure("disk full"));
        }, All());
        Add("store: saving the calendar list fails the account",
            w => w.Fail("store.apply_calendar_changes google:1 full=true changed=[primary,team] removed=[] next=list-1", new StoreFailure("disk full")),
            All());
        Add("store: reading the list token fails the account",
            w => w.Fail("store.calendar_list_sync_token google:1", new StoreFailure("database is locked")), All());
        Add("store: reading the second account's sign-in fails",
            w =>
            {
                w.AddAccount("google:2", "fake", "you@example.com", "other-token");
                w.Fail("store.account_secret google:2", new StoreFailure("database is locked"));
            },
            All());
        Add("store: reading the calendars fails the account",
            w => w.Fail("store.calendars google:1", new StoreFailure("database is locked")), All());
        Add("store: reading a calendar's token fails that calendar",
            w => w.Fail("store.event_sync_token google:1 primary", new StoreFailure("database is locked")), All());
        Add("store: saving a calendar's events fails that calendar",
            w => w.Fail("store.apply_event_changes google:1 primary full=true changes=[primary-event] next=primary-1", new StoreFailure("disk full")),
            All());
        Add("store: saving the sync time fails the account",
            w => w.Fail("store.set_account_synced google:1 2026-11-06T12:00:00Z", new StoreFailure("disk full")), All());

        // Several accounts.
        Add("accounts: each account is synced in the cache's order with its own outcome", w =>
        {
            w.AddAccount("google:2", "fake", "you@example.com", "other-token");
            w.AddAccount("google:3", "fake", "them@example.com", "third-token");
            w.Store.SetState("google:3", AccountState.NeedsSignIn);
            w.AddAccount("other:1", "other", "else@example.com", "else-token");
            w.Fail("connection.calendar_changes google:2 token=-", new HttpRequestException("No route to host"));
        }, All());
        Add("accounts: offline when every account is", w =>
        {
            w.AddAccount("google:2", "fake", "you@example.com", "other-token");
            w.Fail("connection.calendar_changes google:1 token=-", new HttpRequestException("No route to host"));
            w.Fail("connection.calendar_changes google:2 token=-", new HttpRequestException("No route to host"));
        }, All());
        Add("accounts: none", w => w.Store.Accounts.Clear(), All());
        Add("accounts: two providers", w =>
        {
            w.AddProvider("other");
            w.AddAccount("other:1", "other", "else@example.com", "else-token");
        }, All());

        Write(folder, "sync", cases);
    }

    /// <summary>One step of a case: an action ("sync_all" or "sync_account &lt;id&gt;"), after changing the script.</summary>
    private sealed record SyncStep(string Action, Action<SyncWorld>? Before);

    /// <summary>What the scripted cache throws.</summary>
    private sealed class StoreFailure(string message) : Exception(message);

    /// <summary>A case's stand-ins and the calls they've seen.</summary>
    private sealed class SyncWorld
    {
        private readonly Dictionary<string, (Exception Error, bool Cancels)> _failures = [];
        private readonly HashSet<string> _cancelAfter = [];
        private readonly Dictionary<string, SyncConnection> _connections = [];
        private SyncEngine? _engine;

        public SyncWorld()
        {
            Store = new SyncStore(this);
            Clock = new SyncClock(this);
            Providers.Add(new SyncProvider("fake", this));
            AddAccount(SyncAccount, "fake", "me@example.com", "refresh-token");
        }

        public JsonArray Calls { get; set; } = new();

        public CancellationTokenSource Cancel { get; } = new();

        public SyncStore Store { get; }

        public SyncClock Clock { get; }

        public List<SyncProvider> Providers { get; } = [];

        private SyncEngine Engine => _engine ??= new(Store, Providers, new SyncProtector(this), Clock, NullLogger<SyncEngine>.Instance);

        public SyncConnection Connection(string account = SyncAccount)
        {
            if (!_connections.TryGetValue(account, out var connection))
            {
                connection = _connections[account] = new SyncConnection(account, this);
            }

            return connection;
        }

        public void AddAccount(string id, string provider, string email, string secret)
        {
            Store.Accounts.Add(new AccountRecord(id, provider, email, null, Store.Accounts.Count, AccountState.Ok, null));
            Store.Secrets[id] = Encoding.UTF8.GetBytes(secret);
        }

        public void AddProvider(string id) => Providers.Add(new SyncProvider(id, this));

        public void Fail(string call, Exception error, bool cancels = false) => _failures[call] = (error, cancels);

        /// <summary>The call answers, but the token is cancelled while it does, as when the app quits then.</summary>
        public void CancelAfter(string call) => _cancelAfter.Add(call);

        /// <summary>
        /// Records a call, then throws its scripted failure, or returns <paramref name="answer"/>'s value. With
        /// <paramref name="refusesWhenCancelled"/>, it throws <see cref="TaskCanceledException"/> once the token is
        /// cancelled, as the real cache's SQLite commands do.
        /// </summary>
        public T Answer<T>(string call, Func<T> answer, Func<T, JsonNode?> show, bool refusesWhenCancelled = false)
        {
            var entry = new JsonObject { ["call"] = call };
            Calls.Add(entry);
            try
            {
                if (refusesWhenCancelled && Cancel.IsCancellationRequested)
                {
                    throw new TaskCanceledException();
                }

                if (_failures.TryGetValue(call, out var failure))
                {
                    if (failure.Cancels)
                    {
                        Cancel.Cancel();
                        entry["cancelled"] = true;
                    }

                    throw failure.Error;
                }

                var value = answer();
                entry["answer"] = show(value);
                if (_cancelAfter.Contains(call))
                {
                    Cancel.Cancel();
                    entry["cancelled"] = true;
                }

                return value;
            }
            catch (Exception ex)
            {
                entry["throws"] = ex.GetType().Name;
                entry["message"] = ex.Message;
                throw;
            }
        }

        public void Answer(string call, Action action, bool refusesWhenCancelled = false) => Answer<object?>(call, () =>
        {
            action();
            return null;
        }, _ => null, refusesWhenCancelled);

        /// <summary>A call to the cache, which refuses it once the token is cancelled.</summary>
        public T Cache<T>(string call, Func<T> answer, Func<T, JsonNode?> show) =>
            Answer(call, answer, show, refusesWhenCancelled: true);

        public void Cache(string call, Action action) => Answer(call, action, refusesWhenCancelled: true);

        public JsonObject Run(string action)
        {
            try
            {
                if (action == "sync_all")
                {
                    var report = Engine.SyncAllAsync(Cancel.Token).GetAwaiter().GetResult();
                    return new JsonObject
                    {
                        ["accounts"] = new JsonArray(report.Accounts.Select(a => (JsonNode)Show(a)).ToArray()),
                        ["events_changed"] = report.EventsChanged,
                        ["is_offline"] = report.IsOffline,
                    };
                }

                string account = action["sync_account ".Length..];
                return Show(Engine.SyncAccountAsync(account, Cancel.Token).GetAwaiter().GetResult());
            }
            catch (Exception ex)
            {
                return new JsonObject { ["throws"] = ex.GetType().Name, ["message"] = ex.Message };
            }
        }

        private static JsonObject Show(AccountSyncResult result) => new()
        {
            ["account_id"] = result.AccountId,
            ["outcome"] = result.Outcome.ToString(),
            ["calendars_synced"] = result.CalendarsSynced,
            ["events_changed"] = result.EventsChanged,
            ["failed_calendars"] = new JsonArray(result.FailedCalendars.Select(c => (JsonNode)c).ToArray()),
            ["error"] = result.Error,
        };
    }

    private static string SyncTime(DateTimeOffset time) => time.UtcDateTime.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'");

    private static string SyncToken(string? token) => token ?? "-";

    private static JsonArray SyncList(IEnumerable<string> items) => new(items.Select(i => (JsonNode)i).ToArray());

    /// <summary>A cache that keeps accounts, sign-ins, calendars and sync tokens, as the real one does.</summary>
    private sealed class SyncStore(SyncWorld world) : ICalendarStore
    {
        private readonly Dictionary<string, string?> _listTokens = [];
        private readonly Dictionary<(string, string), string?> _eventTokens = [];

        public List<AccountRecord> Accounts { get; } = [];

        public Dictionary<string, byte[]> Secrets { get; } = [];

        public List<CalendarRecord> Calendars { get; } = [];

        public void SetState(string account, AccountState state) => Update(account, a => a with { State = state });

        public void SetProvider(string account, string provider) => Update(account, a => a with { ProviderId = provider });

        public Task<IReadOnlyList<AccountRecord>> GetAccountsAsync(CancellationToken cancellationToken = default) =>
            Task.FromResult(world.Cache<IReadOnlyList<AccountRecord>>("store.accounts", () => Accounts.ToList(), accounts =>
                new JsonArray(accounts.Select(a => (JsonNode)new JsonObject
                {
                    ["id"] = a.Id,
                    ["provider_id"] = a.ProviderId,
                    ["email"] = a.Email,
                    ["sort_order"] = a.SortOrder,
                    ["state"] = a.State.ToString(),
                    ["last_synced_utc"] = a.LastSyncedUtc is { } synced ? SyncTime(synced) : null,
                }).ToArray())));

        public Task<byte[]?> GetAccountSecretAsync(string accountId, CancellationToken cancellationToken = default) =>
            Task.FromResult(world.Cache("store.account_secret " + accountId, () => Secrets.GetValueOrDefault(accountId),
                secret => secret is null ? null : (JsonNode)Encoding.UTF8.GetString(secret)));

        public Task SetAccountStateAsync(string accountId, AccountState state, CancellationToken cancellationToken = default)
        {
            world.Cache($"store.set_account_state {accountId} {state}", () => SetState(accountId, state));
            return Task.CompletedTask;
        }

        public Task SetAccountSyncedAsync(string accountId, DateTimeOffset syncedUtc, CancellationToken cancellationToken = default)
        {
            world.Cache($"store.set_account_synced {accountId} {SyncTime(syncedUtc)}",
                () => Update(accountId, a => a with { LastSyncedUtc = syncedUtc }));
            return Task.CompletedTask;
        }

        public Task<IReadOnlyList<CalendarRecord>> GetCalendarsAsync(string? accountId = null, CancellationToken cancellationToken = default) =>
            Task.FromResult(world.Cache<IReadOnlyList<CalendarRecord>>("store.calendars " + accountId,
                () => Calendars.Where(c => c.AccountId == accountId).ToList(), calendars => SyncList(calendars.Select(c => c.Id))));

        public Task<string?> GetCalendarListSyncTokenAsync(string accountId, CancellationToken cancellationToken = default) =>
            Task.FromResult(world.Cache("store.calendar_list_sync_token " + accountId, () => _listTokens.GetValueOrDefault(accountId),
                token => token is null ? null : (JsonNode)token));

        public Task ApplyCalendarChangesAsync(string accountId, CalendarListChanges changes, CancellationToken cancellationToken = default)
        {
            string call = $"store.apply_calendar_changes {accountId} full={(changes.IsFullSync ? "true" : "false")} " +
                          $"changed=[{string.Join(',', changes.Changed.Select(c => c.Id))}] " +
                          $"removed=[{string.Join(',', changes.RemovedIds)}] next={SyncToken(changes.NextSyncToken)}";
            world.Cache(call, () =>
            {
                Calendars.RemoveAll(c => c.AccountId == accountId
                                         && (changes.IsFullSync || changes.Changed.Any(n => n.Id == c.Id) || changes.RemovedIds.Contains(c.Id)));
                Calendars.AddRange(changes.Changed);
                _listTokens[accountId] = changes.NextSyncToken;
            });
            return Task.CompletedTask;
        }

        public Task<string?> GetEventSyncTokenAsync(string accountId, string calendarId, CancellationToken cancellationToken = default) =>
            Task.FromResult(world.Cache($"store.event_sync_token {accountId} {calendarId}",
                () => _eventTokens.GetValueOrDefault((accountId, calendarId)), token => token is null ? null : (JsonNode)token));

        public Task ApplyEventChangesAsync(string accountId, string calendarId, EventChangeSet changes, CancellationToken cancellationToken = default)
        {
            string call = $"store.apply_event_changes {accountId} {calendarId} full={(changes.IsFullSync ? "true" : "false")} " +
                          $"changes=[{string.Join(',', changes.Changes.Select(c => (c.IsRemoved ? "-" : "") + c.EventId))}] " +
                          $"next={SyncToken(changes.NextSyncToken)}";
            world.Cache(call, () => _eventTokens[(accountId, calendarId)] = changes.NextSyncToken);
            return Task.CompletedTask;
        }

        public Task SaveAccountAsync(AccountRecord account, byte[] protectedSecret, CancellationToken cancellationToken = default) =>
            throw new NotSupportedException();

        public Task RemoveAccountAsync(string accountId, CancellationToken cancellationToken = default) =>
            throw new NotSupportedException();

        public Task SetCalendarVisibleAsync(string accountId, string calendarId, bool visible, CancellationToken cancellationToken = default) =>
            throw new NotSupportedException();

        public Task ApplyLocalChangesAsync(string accountId, string calendarId, IReadOnlyList<EventChange> changes, CancellationToken cancellationToken = default) =>
            throw new NotSupportedException();

        public Task<IReadOnlyList<StoredEvent>> GetEventsAsync(DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken = default) =>
            throw new NotSupportedException();

        public Task<StoredEvent?> GetEventAsync(EventKey key, CancellationToken cancellationToken = default) =>
            throw new NotSupportedException();

        public Task<IReadOnlyList<StoredEvent>> GetOccurrenceOverridesAsync(EventKey series, CancellationToken cancellationToken = default) =>
            throw new NotSupportedException();

        public Task<CacheStats> GetStatsAsync(CancellationToken cancellationToken = default) => throw new NotSupportedException();

        private void Update(string account, Func<AccountRecord, AccountRecord> change)
        {
            int i = Accounts.FindIndex(a => a.Id == account);
            Accounts[i] = change(Accounts[i]);
        }
    }

    private sealed class SyncProtector(SyncWorld world) : ISecretProtector
    {
        public byte[] Protect(string secret) => throw new NotSupportedException();

        public string Unprotect(byte[] protectedSecret)
        {
            string text = Encoding.UTF8.GetString(protectedSecret);
            return world.Answer("protector.unprotect " + text, () => text == "unreadable"
                ? throw new CryptographicException("Key not valid for use in specified state.")
                : text, secret => secret);
        }
    }

    private sealed class SyncClock(SyncWorld world) : TimeProvider
    {
        private DateTimeOffset _now = new(2026, 11, 6, 12, 0, 0, TimeSpan.Zero);

        public void Advance(TimeSpan by) => _now += by;

        public override DateTimeOffset GetUtcNow() => world.Answer("clock", () => _now, now => SyncTime(now));
    }

    private sealed class SyncProvider(string id, SyncWorld world) : ICalendarProvider
    {
        public string Id => id;

        public bool IsConfigured => true;

        public ICalendarConnection Connect(string accountId, string secret) =>
            world.Answer($"provider.connect {id} {accountId} {secret}", () => world.Connection(accountId), _ => null);

        public Task<NewAccount> SignInAsync(string? loginHint, CancellationToken cancellationToken) => throw new NotSupportedException();

        public CalendarEvent ParseEvent(string accountId, string calendarId, string payload) => throw new NotSupportedException();

        public string? EventColor(string colorId) => null;
    }

    /// <summary>
    /// One account's connection: lists <see cref="Calendars"/>, and gives each calendar its <see cref="Events"/> (one
    /// "&lt;calendar&gt;-event" unless set) and the next token "&lt;calendar&gt;-1"; an expired token throws
    /// <see cref="SyncTokenExpiredException"/>.
    /// </summary>
    private sealed class SyncConnection(string account, SyncWorld world) : ICalendarConnection
    {
        public List<string> Calendars { get; } = ["primary", "team"];

        public List<string> RemovedCalendars { get; } = [];

        public HashSet<string> ExpiredListTokens { get; } = [];

        public HashSet<string> ExpiredTokens { get; } = [];

        public Dictionary<string, List<string>> Events { get; } = [];

        public Task<CalendarListChanges> GetCalendarChangesAsync(string? syncToken, CancellationToken cancellationToken) =>
            Task.FromResult(world.Answer($"connection.calendar_changes {account} token={SyncToken(syncToken)}", () =>
                syncToken is not null && ExpiredListTokens.Contains(syncToken)
                    ? throw new SyncTokenExpiredException("410 Gone")
                    : new CalendarListChanges(
                        syncToken is null,
                        Calendars.Where(c => !RemovedCalendars.Contains(c)).Select(c => new CalendarRecord(
                            account, c, c, "Europe/Warsaw", "#4285f4", "#ffffff", CalendarAccess.Owner, c == "primary", true, [])).ToList(),
                        RemovedCalendars.ToList(),
                        "list-1"),
                changes => new JsonObject
                {
                    ["full"] = changes.IsFullSync,
                    ["changed"] = SyncList(changes.Changed.Select(c => c.Id)),
                    ["removed"] = SyncList(changes.RemovedIds),
                    ["next"] = changes.NextSyncToken,
                }));

        public Task<EventChangeSet> GetEventChangesAsync(string calendarId, string? syncToken, CancellationToken cancellationToken) =>
            Task.FromResult(world.Answer($"connection.event_changes {account} {calendarId} token={SyncToken(syncToken)}", () =>
            {
                if (syncToken is not null && ExpiredTokens.Contains(syncToken))
                {
                    throw new SyncTokenExpiredException("410 Gone");
                }

                var changes = Events.GetValueOrDefault(calendarId) ?? [calendarId + "-event"];
                return new EventChangeSet(syncToken is null, changes.Select(Change).ToList(), calendarId + "-1");

                EventChange Change(string id)
                {
                    if (id.StartsWith('-'))
                    {
                        return new EventChange(id[1..], null, null);
                    }

                    var evt = new CalendarEvent
                    {
                        Key = new EventKey(account, calendarId, id),
                        Start = EventTime.At(DateTimeOffset.UnixEpoch),
                        End = EventTime.At(DateTimeOffset.UnixEpoch.AddHours(1)),
                    };
                    return new EventChange(id, evt, "{}");
                }
            }, changes => new JsonObject
            {
                ["full"] = changes.IsFullSync,
                ["changes"] = SyncList(changes.Changes.Select(c => (c.IsRemoved ? "-" : "") + c.EventId)),
                ["next"] = changes.NextSyncToken,
            }));

        public Task<IReadOnlyList<CalendarEvent>> GetOccurrencesAsync(
            string calendarId, string seriesId, DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken) =>
            throw new NotSupportedException();

        public Task<IReadOnlyList<CalendarEvent>> GetExpandedEventsAsync(
            string calendarId, DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken) =>
            throw new NotSupportedException();

        public Task RevokeAsync(CancellationToken cancellationToken) => throw new NotSupportedException();

        public Task<IReadOnlyList<EventChange>> CreateEventAsync(
            string calendarId, Dayflower.Core.Editing.EventEdit edit, bool notifyGuests, CancellationToken cancellationToken) =>
            throw new NotSupportedException();

        public Task<IReadOnlyList<EventChange>> UpdateEventAsync(
            Dayflower.Core.Editing.EventTarget target, Dayflower.Core.Editing.EventEdit edit, Dayflower.Core.Editing.EditScope scope,
            bool notifyGuests, CancellationToken cancellationToken) =>
            throw new NotSupportedException();

        public Task<IReadOnlyList<EventChange>> DeleteEventAsync(
            Dayflower.Core.Editing.EventTarget target, Dayflower.Core.Editing.EditScope scope, bool notifyGuests,
            CancellationToken cancellationToken) =>
            throw new NotSupportedException();

        public Task<IReadOnlyList<EventChange>> RespondAsync(
            Dayflower.Core.Editing.EventTarget target, Dayflower.Core.Editing.Rsvp rsvp, Dayflower.Core.Editing.EditScope scope,
            CancellationToken cancellationToken) =>
            throw new NotSupportedException();

        public Task<IReadOnlyDictionary<string, FreeBusy>> GetFreeBusyAsync(
            IReadOnlyList<string> emails, DateTimeOffset from, DateTimeOffset to, CancellationToken cancellationToken) =>
            throw new NotSupportedException();
    }
}
