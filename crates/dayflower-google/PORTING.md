# Porting notes: `Dayflower.Providers.Google` to `dayflower-google`

Step 4 of [docs/RUST-PORT.md](../../docs/RUST-PORT.md): Google sign-in, the Calendar API, and events read and written
as Google has them. The parity contract (section 2 of the plan) compares one HTTP exchange at a time: the same request
for the same change, and the same answer read as the same events. On 2026-12-09 the owner decided that the Rust app
reaches Google through Windows' own WinHTTP, that input Google never sends may be refused but never read differently,
and that headers the HTTP code adds itself may differ (section 8).

## Items

| C# (`src/Dayflower.Providers.Google`) | Rust (`crates/dayflower-google/src`) | Notes |
|---|---|---|
| `GoogleCalendarProvider` | `GoogleCalendarProvider` (`lib.rs`) | Takes an `Environment` (the web, the browser, the clock, retry waits) where C# takes an `HttpClient`, a browser opener and a `TimeProvider`. Google's eleven event colours as C# lists them. `connect` can't fail: for a build without an OAuth client, where C# throws on connecting, each call fails with C#'s message instead. |
| `GoogleOAuthSettings` | `GoogleOAuthSettings` (`oauth.rs`), `build.rs` | The same scopes. `from_build` reads what `build.rs` built in: `google-oauth.local.props` at the repository's root, which wins as an MSBuild property does, else the `GoogleOAuthClientId` and `GoogleOAuthClientSecret` environment variables. Neither is in the repository or printed. |
| `GoogleOAuthClient`, `GoogleSignIn`, `AccessToken`, `OAuthErrorException` | `OAuthClient`, `SignIn`, `AccessToken` (`oauth.rs`) | Sign-in, renewal and revoking as C# does them, form fields in C#'s order and escaped as `FormUrlEncodedContent` does. Google's OAuth errors keep C#'s message ("Google OAuth error ... (HTTP ...).") as `ProviderError::Other`; `invalid_grant`, `unauthorized_client` and `invalid_client` on renewal mean signing in again. The sign-in's access token and granted scopes aren't kept: the app never used them. |
| `GoogleTokenSource` | `TokenSource` (`oauth.rs`) | A mutex in place of the semaphore, with the cancel flag checked again once it's held, as C#'s wait for the semaphore stops when cancelled; one renewal however many ask at once; renewed two minutes before it expires, or when asked to. |
| `LoopbackReceiver` | `Loopback` (`oauth.rs`) | A socket on 127.0.0.1 with a random port, polled so cancelling stops it; the request line read as ASCII up to 16 KiB, and the same pages, byte for byte. |
| `Pkce` | `random_string`, `challenge`, `from_base64_url` (`oauth.rs`) | 32 random bytes in URL-safe Base64; the S256 challenge of the verifier's ASCII bytes (`?` for each UTF-16 unit of anything else, as `Encoding.ASCII`); Base64 read leniently about unused bits, as .NET reads it. |
| `GoogleCalendarApi`, `GoogleApiException` | `Api` (`api.rs`), `ProviderError::Refused` | Five tries; retry waits of 1, 2, 4 and 8 seconds plus up to a quarter second at random; a POST retried only on rate limits; one renewal on a 401, which uses up a try; 410 an expired sync token only on a GET with one. `Refused` keeps the status, the reason and C#'s whole message, part of which the app shows. |
| `GoogleCalendarConnection` | `GoogleCalendarConnection` (`connection.rs`) | Every call as C# makes it, in C#'s order, with its addresses escaped as `Uri.EscapeDataString` does. |
| `GoogleEventMapper`, `GoogleCalendarMapper` | `map_event`, `map_calendar`, `is_removed_calendar` (`mapping.rs`) | Each field read in C#'s order with `JsonElement`'s rules, so an error comes where C#'s exception does. |
| `GoogleEventWriter` | `build`, `continuation_of`, `time` (`writer.rs`) | Properties set in C#'s order, which is the order they're sent in. Parts copied from Google are copied as C#'s `JsonNode` does it, lazily in effect: a part C# can't copy fails only if it's changed or still in the body when it's sent, not when it's dropped or replaced. |
| System.Text.Json's `JsonDocument`, `JsonElement` and `JsonNode`, and `ReadAsStringAsync` | `json.rs`, `http::answer_text` | Strict RFC 8259 text, at most 64 levels; a lookup searches from the last property back, the last of two same-named ones winning, and decodes a name with escapes only where `JsonDocument` does (longer as written than the name asked for, which is longer than the text before its first escape, and that text the same), failing there on a broken escape and skipping it anywhere else; text decoded only when read; numbers copied from Google sent back exactly as written; text escaped as .NET's default encoder does (upper-case `\uXXXX`, `+`, `<`, `>`, `&`, `'`, `"` and `` ` `` escaped). An answer is read as `ReadAsStringAsync` reads it for the character sets .NET reads without extra encodings: UTF-8 (bytes that aren't UTF-8 replaced, a leading byte-order mark dropped), ISO-8859-1 and US-ASCII (`?` past ASCII), by the first `charset` of a `Content-Type` in plain HTTP grammar (quoted values without escapes); an empty answer is empty whatever its label; anything else is refused. |
| `DateTimeOffset.Parse`, `DateOnly.ParseExact` and the formats C# writes | `time.rs` | RFC 3339 as Google writes it; decimals made into .NET's 100-nanosecond ticks as .NET does it (a binary sum, a tenth smaller each digit, then rounded halves to even), which differs from rounding the digits half up mostly at exact ties on the eighth digit; see the decided differences for the rest. |
| `HttpClient` | `Http`, `Request`, `Response`, `HttpError` (`http.rs`); `WinHttp` (`winhttp.rs`, Windows only) | WinHTTP with Windows' automatic proxy settings and its certificate store; each step of a request given the timeout the app sets; redirects never followed, since WinHTTP would send the access token on where .NET drops it (Google's API doesn't redirect; a 3xx is an error of the call). A secure address answered without a secure connection (a proxy refusing to connect, 407 included) is "offline", as .NET's failed tunnel is. C#'s HttpClient has its own HTTP code over sockets, with the same Windows proxy settings and Windows' TLS and certificates. |
| .NET's `HttpEnvironmentProxy` (`HttpClient.DefaultProxy` on Windows) | `ProxySetting`, `EnvironmentProxy`, `ProxyAddress` (`proxy.rs`); used by `WinHttp` | `HTTPS_PROXY` for secure addresses, `HTTP_PROXY` (not under CGI) for plain ones, `ALL_PROXY` for whichever gives none, and Windows' settings only when none gives a proxy; `NO_PROXY` as .NET matches it. Each value read as .NET's `GetUriFromString` reads it, credentials included (the secure proxy takes the plain one's when .NET's `Uri` calls the two one address). A proxy asking for a sign-in (407) is given the credentials once, in the first way it offers of Negotiate, NTLM, Digest and Basic, .NET's order, with the domain left out for Digest as .NET does; never the user's own Windows sign-in, which WinHTTP would otherwise send unasked to a proxy it takes for a local one. A host of letters, digits, `-`, `_` and dots that .NET's `Uri` refuses gives no proxy, as in .NET: one is taken when every part starts with a letter or digit, or else when its first part isn't all digits, no part from the third on starts with `-` or `_`, and no part is empty but for one trailing dot (measured with .NET's `UriBuilder` by the fifth review, and recorded). |

## Golden files

Recorded by `tools/Dayflower.DevTool/CorpusGoogle.cs` from the C# provider, run against scripted answers. The random
parts (the state, the PKCE verifier and challenge, Meet request IDs, retry jitter, the loopback port) are checked by
the recorder and the tests and named in place of their values.

| File | Recorded from | Cases | Rust test | Compared / different |
|---|---|---|---|---|
| `tests/corpus/google-events.json` | What the event and calendar mappers make of payloads: Google's recorded answers, every field, and shapes Google never sends | 160 | `src/golden.rs` | 160 / 0 (7 decided) |
| `tests/corpus/google-writes.json` | The writer's insert and patch bodies, word for word, a split's new series, instance IDs and an occurrence's slot | 60 | `src/golden.rs` | 60 / 0 (2 decided) |
| `tests/corpus/google-oauth.json` | The authorization address, PKCE challenges, ID tokens, granted scopes, loopback request lines, and 16 sign-ins through the real loopback receiver (the pages the browser gets, the token request, the outcome) | 60 | `src/golden.rs` | 60 / 0 (3 decided) |
| `tests/corpus/google-proxy.json` | .NET's own reading of the proxy variables (`HttpEnvironmentProxy.TryCreate`, called in the recorder): for 95 sets of variables, Windows' settings or, for ten addresses, the proxy and credentials used or a direct connection | 95 | `src/golden.rs` | 95 / 0 (23 decided) |
| `tests/corpus/google-http.json` | Conversations with a scripted Google: each request (method, address, token, content type, body), the waits between retries, and the result or error, for sync, Google's own expansion, renewals, retries, edits of every scope, answers, free/busy and revoking, answers labelled with other character sets | 112 (118 calls) | `tests/corpus_google_http.rs` | 112 / 0 (5 decided) |

## C# tests

All 52, ported one to one:

- `GoogleOAuthTests` (11): the tests module of `src/oauth.rs`, through the real loopback receiver.
- `GoogleCalendarConnectionTests` (11): `tests/google_calendar_connection.rs`.
- `GoogleEventMapperTests` (6): `tests/google_event_mapper.rs`.
- `GoogleEventWriteTests` (24): 18 in `tests/google_event_write.rs`; the instance IDs (2) in `src/connection.rs`; the
  writer's own (3) in `src/writer.rs`; `Mapper_reads_guest_permissions_and_workspace_details` in
  `tests/google_event_mapper.rs`.

Rust only: in `src/json.rs`, strict JSON, broken escapes, the last property winning, whole numbers and .NET's escaping;
in `src/time.rs`, rounding, refused shapes and exact dates; in `src/oauth.rs`, unescaping that leaves what isn't
UTF-8, a sign-in cancelled while waiting (it stops and frees its port) and a silent browser connection that doesn't
keep a cancelled sign-in waiting; in `src/http.rs`, a retry's wait stopping when cancelled; in `src/winhttp.rs`, a
real request to a server on this PC (method, address, headers, body and the answer), a redirect not followed, a port
nobody listens on, and addresses; in `tests/google_calendar_connection.rs`, calls already cancelled sending nothing
and a call cancelled while another renews the token sending nothing; in
`tests/google_event_write.rs`, a refused split undone even when cancelled meanwhile.

## Decided differences

Each is dated in the plan's section 8.

- 2026-12-09, input Google never sends, refused where C# reads it, each a golden case with its guard (Rust may only
  fail there, and its requests until then are C#'s):
  - times (`REFUSED` in `src/golden.rs`): without an offset (C# reads it in the PC's own zone), without seconds, an
    offset without a colon or with hours alone, a leading space, a decimal comma;
  - an ID token's subject given as `null`, from which C# makes the account ID "google:", and a sign-in answer's
    access token given as `null` (`REFUSED_OAUTH`);
  - an object with a property twice, or a broken property name, in a part C# sends back untouched (as it came,
    twice over): an attendee kept as it is, an unknown field of a split series, another guest when answering
    (`REFUSED_WRITES`, and `REFUSED` in `tests/corpus_google_http.rs`). A part C# changes it can't copy either, and
    one C# drops or replaces it never copies, so neither does Rust;
  - a removed calendar entry without an ID (C# keeps a null one), a renewal's access token given as `null` (C#
    sends a bare "Bearer"), and answers labelled in ways Rust doesn't read: a `Content-Type` .NET can't parse, which
    it reads as unlabelled, and another name for UTF-8 (`REFUSED` in `tests/corpus_google_http.rs`).

  Without a golden case, found by the reviews: more time shapes C# reads (a trailing space or tab, a space before
  `Z`, `+1:00`, `+01:0`, `T 09:00`, a tab or no-break space between date and time, a trailing line break or NUL);
  an ID token whose payload has bytes that aren't UTF-8 in a claim nobody reads; an answer without a character set
  starting with a UTF-16 byte-order mark (or UTF-32 little-endian's, which starts the same way), which C# decodes by
  its mark (with `charset=utf-8`, or UTF-32 big-endian's mark, which .NET doesn't know, both read the bytes as
  UTF-8); answers in character sets
  other than UTF-8, ISO-8859-1 and US-ASCII (UTF-16 or UTF-32 by label); and a redirect (C# follows it, without the
  token where it leads elsewhere). A non-ASCII character in a time, a broken property name where C# decodes it, a
  form feed between JSON values, a character set that doesn't exist, and free/busy `calendars` that aren't an object
  fail in both.
- 2026-12-07, the Rust app's dates end late on 30 December 9999 (jiff's last instant): a time after that is refused.
  One case, "the last moment of 9999".
- 2026-12-09, a proxy from Windows' settings that asks for the user's Windows sign-in (NTLM or Negotiate) and looks
  local gets it, as WinHTTP gives it by itself (decided by the owner); .NET's HttpClient never sends it, so the C# app
  fails behind such a proxy. A proxy from the environment never gets it, as in C#.
- 2026-12-09, headers the HTTP code adds itself: the user agent's version text, WinHTTP's keep-alive and the like.
  Method, address, the access token, the content type and the body are compared, the body word for word.
- 2026-12-08, cancelling: a request already sent finishes or times out; the loopback receiver checks the flag every
  50 ms. A cancelled sign-in, in the browser or the app, is `ProviderError::Cancelled`.

Rust reads a time with a space or a lower-case `t` or `z`, a date-time with more than seven decimals, Base64 with
unused bits at its end, an answer starting with a byte-order mark, a broken property name where C# skips it, and an
answer labelled `"UTF-8"` or with no character set, as C# does; each has a golden case.

- 2026-12-09, the proxy variables, followed as C# follows them, refused where WinHTTP can't do as .NET does (each a
  golden case in `REFUSED_PROXY` and `REFUSED_PROXY_PLAIN`, `src/golden.rs`):
  - proxies .NET uses and WinHTTP can't: `https://`, `socks4://`, `socks4a://` and `socks5://` ones, port 0, the
    user's own Windows sign-in (`:@`), a user name or password beyond ASCII (WinHTTP's Basic sign-in sends Windows'
    code page, .NET UTF-8) or with a NUL (where WinHTTP ends it). Only the requests that would go through such a proxy fail: a SOCKS `HTTP_PROXY` beside a
    usable `HTTPS_PROXY` leaves Google's (secure) requests working;
  - values .NET may read in a way not followed, which fail every request: an unknown scheme such as `socks5h://`
    (.NET finds no proxy there), an IPv4 address written as one number, in hex, with leading zeros or ending in a
    dot, a host with a path (other than one trailing slash), a host part longer than 63 characters or a host longer
    than 253, a leading space, a non-ASCII host or port digit, an IPv6 zone.

  Without a golden case: a variable whose value isn't Unicode text fails every request; a 407 after the credentials
  were given once is "offline" for a secure address and the answer for a plain one, as in .NET.

## Quirks kept

- An event that can't be read is skipped and the sync goes on, but an item that isn't an object fails it: C#'s log
  line reads the item's ID again and throws.
- A cancelled one-off event or series is a removal; a cancelled occurrence is kept, since it hides that occurrence.
- Revoking: a 400 counts as done; any other failure is "offline", as C#'s `EnsureSuccessStatusCode` throws
  `HttpRequestException`.
- A "this and following" split posts the new series first; Google refusing to shorten the old one (sign in again, or
  a 4xx) takes the new one away again, even when cancelled meanwhile; anything else keeps it.
- Free/busy addresses are merged ignoring case: the later entry's times, the first spelling.
- An ID token's payload may use `+` and `/` as well as `-` and `_`.
- A browser connection that drops before its page is written fails the sign-in, as C#'s write throws.

## Follow-ups

- A proxy from Windows' settings that asks for the user's Windows sign-in is untested here (this PC has none): the
  owner's decision below rests on WinHTTP seen signing in to a proxy named `localhost` or `127.0.0.1` from the
  environment before that was turned off, and on .NET's source and a run with a proxy from the environment.
- The golden files can't check the real web: WinHTTP is checked only against a server and a stand-in proxy on this
  PC. Its first run against Google, behind a proxy and with Google's real answers, is step 5's live checks on a test
  account. A Basic sign-in, Digest's first answer, and that no Windows sign-in goes to an NTLM or Negotiate proxy
  from the environment are tested against stand-ins; a completed NTLM, Negotiate or Digest sign-in is not, and
  neither is a proxy from the environment beside a Windows proxy setting (this PC has none).
- WinHTTP's default sign-in policy also applies to the server itself on direct requests and those through Windows'
  settings: a server asking for Negotiate or NTLM in a 401 could get the user's Windows sign-in, where .NET sends none.
  Google never asks that way; untested.
- A proxy variable Dayflower can't read or a proxy it can't use fails each request with a message saying so, but it
  reaches the app as "offline" (`ProviderError::Offline`): the screens' step decides whether the user sees the
  message.
- The app builds the `WinHttp` session in step 6, with C#'s user agent ("Dayflower/<version>") and its 60 seconds.
  WinHTTP's timeout counts each step of a request (resolving, connecting, sending, receiving); C#'s counted the whole
  request.
- Mac and Linux need their own `Http` later.
- `GoogleOAuthSettings`, `NewAccount`, `Request` and the internal token types print their secrets when shown for
  debugging, as C#'s records do. Nothing logs them now; step 6, which adds the app's logging, should redact them.
- The texts of .NET's own exceptions (a broken answer, a missing key) differ from Rust's. The provider's warnings
  reach only the log, now as `tracing` events, but C#'s edit dialog shows an unexpected error's text ("Something went
  wrong", `EventEditService.cs:168`): the screens' step decides what the Rust app shows there.
- `a_call_cancelled_while_another_renews_sends_nothing` relies on timing: under heavy load the second call may stop at
  its first check instead of after the lock, and pass without exercising that check.

## Verification

Run on 2026-12-09, Windows x64:

- `cargo test -p dayflower-google --locked`: the five golden tests (375 cases and 118 calls, 0 different, 40
  decided), the 52 ported C# tests and 31 Rust-only tests pass.
- The tests were seen failing on 122 breaks of the code, among them: the fifth review's fix (.NET's host rule
  ignored, and each of its parts: empty parts, an all-digit first part, a dash from the third part on, a dash in
  the second part refused, long parts), a guest entry that isn't an object read as having no `self`; the fourth
  review's fixes (the Windows sign-in
  allowed, the domain sent with Digest, empty host parts and a last part of dashes taken, the user's own entry's copy
  error replaced, a UTF-16 mark refused under `charset=utf-8`, UTF-32 big-endian's mark refused); the proxy (not set on a request, a refused
  tunnel read as Google's answer, no sign-in, the domain dropped, signing in again and again, an unreadable or
  unusable proxy used, credentials not shared by one address, the slash and the port after it, the leading dot,
  CGI, `ALL_PROXY`, the Windows sign-in, non-ASCII and NUL credentials, odd IPv4 forms and a trailing dot, a password
  without a user, a non-ASCII port digit, SOCKS, port 0, IPv6 compared as text, the domain split, untrimmed
  `NO_PROXY` entries, the password shown when debugging); white space in a label beyond spaces and tabs,
  anything but printable ASCII in a quoted value, each body's own check with the final one in `to_json` gone (an
  insert or patch, a split, an answer); the third review's fixes (an empty answer's label
  read, UTF-16 marks read as UTF-8, ISO-8859-1 refused, US-ASCII read as ISO-8859-1, parameters split inside quotes,
  every current attendee copied at once, a body sent with a part that can't be copied); the second review's fixes (any character set read
  as UTF-8, no content type from WinHTTP, and the broken-name rule both ways: every broken name an error, and none);
  the first review's fixes (a non-ASCII time read by
  position, decimals rounded half away from zero, broken names skipped in a lookup, a property twice copied, a
  byte-order mark kept, a form feed taken as white space, the cancel check after the token's lock, redirects
  followed), lower-case `t`, Base64's unused bits, a `null`
  access token, each cancel check (a retry's wait, revoking, the loopback's accept and read, and the token endpoint's
  and token source's together), each escaped character, the last property
  winning, the depth limit, a trailing comma, the rounding, the offset limit, lower-case `z`, the space before the
  time, free/busy and every mapper choice, the writer's nulls and its guest handling, five tries, a POST retried, the
  401 renewal and its try, 403 retried for any reason, the token's lifetime and renewal margin, the OAuth errors that
  mean signing in again, form spaces, the consent prompt, an empty hint, the state check, revoking's 400, the 404
  page, the callback path, unreadable events stopping the sync, a cancelled occurrence, the split's undo (on a server
  error, and when cancelled), its notifying, the series' zone, the first page's sync token (calendars and events), a
  split series' instance IDs, an all-day slot, an old comment kept, and fractions in a window. Two breaks change
  nothing: treating a 410 on any method as an expired token (only GETs carry a sync token), and giving a split's new
  series the edit's rule again (it already has it). A third check of the cancel flag, before each API request, was
  removed: the token source just before it checks the flag already.
- An independent review on 2026-12-09 recorded about 1,800 more cases from C# and found seven differences (a crash on
  a non-ASCII time, the rounding, broken property names, properties twice, a call cancelled during a renewal, the
  token sent on through a redirect, a leading byte-order mark), each fixed with a golden case or a test that failed
  before the fix, and the refusals listed above. 8 threads asking for a token at once renewed it once.
- A second review the same day confirmed those fixes with about 3,500 time cases (0 different) and found two more:
  the answer's character set was ignored, and the broken-name fix refused 26 cases C# reads (one turned "sign in
  again" into a plain failure). Both are fixed with golden cases.
- A third review the same day confirmed the broken-name rule against .NET's source (15,720 generated cases, 0
  different) and found gaps in the character-set fix (a label hidden in a quoted value, UTF-16 marks, empty answers,
  a failed header read) and parts copied that C# never copies. Those are fixed with golden cases and tests; it
  suggested reading ISO-8859-1 and US-ASCII exactly, so a proxy's error page in Latin-1 is retried as in C#. Those
  fixes are checked by the breaks above, not by a fourth review. Writing a body checks it once more, so a part that
  can't be sent never goes out; with every builder checking its own, removing that last check alone changes nothing.
- The proxy variables were followed after the owner's answer the same day: .NET's own reading recorded in 68 cases
  (the recorder calls `HttpEnvironmentProxy.TryCreate`), and WinHTTP checked against a stand-in proxy on this PC
  (a plain request, a refused tunnel, a Basic sign-in with a domain, no credentials, direct connections). One request
  without an account went to Google's API host to see WinHTTP's security flags on a real secure connection.
- A fourth review the same day, of the last three commits, recorded .NET's reading of 817 generated sets of proxy
  variables and ran WinHTTP and .NET side by side against stand-in proxies. It found five differences, each fixed
  with a golden case or a test that failed before the fix: WinHTTP signing in to a proxy from the environment with the
  user's Windows account (.NET never does), hosts .NET refuses used as proxies, the domain sent as Digest's realm,
  the wrong error text when the user's own guest entry can't be copied, and byte-order marks refused where .NET reads
  the bytes as UTF-8. After the fixes all 817 readings match (0 different, 209 refused by design). .NET's Basic
  sign-in with a domain was run against a stand-in afterwards: `CORP\me:p@ss`, as the Rust test expects.
- A fifth, short review the same day, of the fourth review's fixes, confirmed four of them and found the host rule
  for the fix of hosts .NET refuses was a guess: it measured .NET's own rule with `UriBuilder` and recorded 122 more
  readings. The rule above replaces the guess; all 95 recorded cases, the fourth review's 817 readings and the fifth
  review's 122 match (0 different; the rest refused by design). It also suggested that C# fails on any guest entry
  that isn't an object when answering an invitation, where Rust would fail only on the user's own: Rust already
  fails on any (reading its `self` flag), now with two golden cases. Afterwards, every host of one to four parts
  made of `a`, `1`, `-`, `-a` and empty parts, with and without a trailing dot (1,405), was read by .NET's
  `HttpEnvironmentProxy` and compared: 0 different, 8 refused by design (number-like hosts).
- `build.rs` with made-up values, in a scratch crate with its own build folder: a local props file and environment
  variables both set gave the file's values; the variables alone gave theirs; neither, or only a client ID, gave no
  client. The made-up file was deleted afterwards.
