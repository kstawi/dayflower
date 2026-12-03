# Google verification

Google reviews apps that use sensitive scopes before lifting the 100-user cap and the "Google hasn't verified this
app" warning. For Dayflower that's one scope, `calendar.events`; the calendar list, free/busy and sign-in scopes are
non-sensitive. The Google Cloud project has one OAuth client, **Dayflower desktop** (Desktop app).

## Where it stands

| Step | State |
|---|---|
| Homepage and privacy policy | Live at <https://getdayflower.com/> since 2026-11-17 (GitHub Pages with a custom domain, HTTPS enforced). The old `https://kstawi.github.io/dayflower/` redirects there |
| Search Console | Domain property `getdayflower.com` verified 2026-11-17 with a DNS TXT record (keep it). Earlier, for the `github.io` address: `https://kstawi.github.io/` (HTML file in the `kstawi.github.io` repo, 2026-11-06) and the exact homepage (2026-11-09) |
| Branding | Home page `https://getdayflower.com/`, privacy policy `https://getdayflower.com/privacy.html` and authorized domain `getdayflower.com`, saved 2026-11-17 (this updated the open verification request) |
| Data access | All six scopes declared, with the reason below |
| Brand verification | The automatic check failed on 2026-11-07, 11-09 and 11-10: "home page `https://kstawi.github.io/dayflower/` isn't registered to you". The appeal (2026-11-10) was refused by email on 2026-11-12: the homepage and privacy policy must be on a verified domain you own, then the request updated and Google's email answered. After the move to `getdayflower.com` (2026-11-17), Verification Center › progress shows "Homepage requirements" and "Brand promotion guidelines" passed (checked 2026-11-17) |
| Demo video | Recorded 2026-11-09 (5:44, captions, no sound), on YouTube (unlisted) and linked under Data access. The link stays out of this public repo: the video shows the client ID and the signed-in accounts. It leaves out two shots: replying to an invitation (11) and removing the account (14), as removing revokes access for every Dayflower signed in with that account. Google showed the "already has some access" consent, so the scopes appear under "6 services" |
| Data access verification | Submitted on 2026-11-10 together with the brand appeal; the scope reason's link was updated to the new domain on 2026-11-17, and Google's email of 2026-11-12 answered in its thread on 2026-11-18. On 2026-11-19 Verification Center › progress showed "App functionality" and "Request minimal scopes" passed, and "Privacy policy requirements" failed: the policy didn't say with whom Google user data is shared, transferred or disclosed, or how it's protected. `PRIVACY.md` got both sections the same day. Its URL didn't change, so there's nothing to resubmit: once the new policy is live, reply in Google's email thread of 2026-11-19 |
| Verified | By 2026-11-24, Verification Center shows the brand and data access verified. A fresh sign-in no longer shows "Google hasn't verified this app" (checked 2026-12-03) |

## Why Dayflower needs `calendar.events`

As entered under Data access › How will the scopes be used:

> Dayflower is an open-source Windows desktop calendar (https://getdayflower.com/) that shows a user's
> Google calendars and lets them manage their events. It uses calendar.events to read the user's events, to show them
> in day, week, month and agenda views, raise the reminders set in Google Calendar as desktop notifications and offer
> a Join button for video meetings; and to make the changes the user asks for in the app: create, edit, move and
> delete events, reply to invitations, add a Google Meet link and set reminders. A narrower scope is not enough:
> calendar.events.readonly cannot make these changes, and Dayflower deliberately does not request the broader calendar
> scope, as it never creates, shares or deletes calendars. Calendar data goes only between Google and the user's own
> PC, where it is cached; Dayflower has no servers and sends it nowhere else.

## The demo video

Google wants to see the whole sign-in, with the consent screen in English and the OAuth client ID visible in the
browser's address bar, and then each use of the sensitive scope in the app. The "unverified app" screen will appear
and should stay in the video. Aim for 4–5 minutes, no narration needed: short captions (below) say what's happening.

### Before recording

1. **The personal account** (the developer contact address) signs in, not a separate demo account. Its Google language
   must be English (Google Account › Personal info › General preferences for the web › Language), so the consent
   screen is in English.
2. **Demo events**: a separate **Dayflower demo** calendar in that account with made-up events for the recording
   week (imported from an `.ics` file under Google Calendar › Settings › Import & export): a weekly meeting, a few
   ordinary events, two that overlap, all-day events, and one with a Google Meet link. Shot 11 needs an invitation
   from another account; skip it unless there's an account you don't mind showing.
3. **A clean Dayflower** that has only the demo account: a separate test install, so your own copy and data stay out
   of it (`.\tools\Pack.ps1 -Version 0.7.0 -PackId DayflowerDemo`, then run its `Setup.exe`; uninstall it afterwards).
   Run its installer from Explorer, not from a sandboxed shell (such as one inside a packaged app), whose AppData and
   registry writes Windows doesn't see, and turn off its Start with Windows. Start it with
   `%LocalAppData%\DayflowerDemo\current\Dayflower.exe` rather than from Start, whose entry is named
   "Dayflower (DayflowerDemo)". **Quit your everyday Dayflower while recording** (Settings › Quit): its reminders
   would show up as "Dayflower" too, with your real events.
4. **A browser window that only knows the demo account**: a new browser profile signed in to it, opened last so that
   Dayflower's sign-in lands there, and Google Calendar open in a second tab of it.
5. **A clean screen**: close other windows, and turn on Do Not Disturb except for Dayflower (Settings › System ›
   Notifications › Set priority notifications), so only Dayflower's notifications show.
6. **Record** with Snipping Tool (Win+Shift+R, then drag over the whole screen) at 1920×1080 if you can.

### Shot list

| # | Time | Do | Caption |
|---|---|---|---|
| 1 | 0:00 | Show the homepage <https://getdayflower.com/>, scroll to "How Dayflower uses your Google data". | Dayflower, a Windows calendar for Google Calendar. OAuth client: Dayflower desktop. |
| 2 | 0:15 | Start Dayflower. It's empty: "Add a Google account to get started". Click **Add account**. | Signing in with Google. |
| 3 | 0:25 | The browser opens Google's sign-in. Choose the demo account. On "Google hasn't verified this app", click **Advanced**, then **Go to Dayflower (unsafe)**. | The app is awaiting verification, so Google shows this warning. |
| 4 | 0:45 | On the consent screen, click into the address bar and move along the URL until `client_id=…` shows (it matches the client ID under Clients). Show the app name and the list of permissions; tick every box if Google shows boxes. Click **Continue**. | The consent screen for the Dayflower desktop client, asking for calendar.events. |
| 5 | 1:05 | The browser says "You're signed in". Switch back to Dayflower: the demo calendars and this week's events appear. | calendar.events (read): the user's events in Dayflower. |
| 6 | 1:20 | Switch between Day, Week, Month and Agenda. | Every view is read with calendar.events. |
| 7 | 1:40 | Open the event with Google Meet: its details and the **Join** button. Click **Join**: Meet opens in the browser. | Join uses the meeting link in the event (calendar.events). |
| 8 | 2:00 | Create an event: Ctrl+N, **Add title** "Demo planning", pick a time, **Add guests** (another address), **Check availability**, **Add Google Meet video conferencing**, add a notification. **Save**, then **Don't send** when asked about invitation emails. | calendar.events (write): creating an event with a guest and a Meet link. |
| 9 | 2:35 | Switch to Google Calendar in the browser and refresh: the new event is there, with its guest and Meet link. | The change is in the user's Google Calendar. |
| 10 | 2:50 | Back in Dayflower, drag the event to another time. Open it, change the title, **Save**, **Don't send**. Refresh Google Calendar: both changes are there. | calendar.events (write): editing and moving an event. |
| 11 | 3:20 | Open the invitation from the other account. Under **Going?** click **Yes**, add a note, **Send**. In Google Calendar, the demo account is now "Going". | calendar.events (write): replying to an invitation. |
| 12 | 3:45 | Create an event starting in two minutes, with a Google Meet link and a one-minute notification, and wait: Dayflower's reminder notification appears, with Join and Snooze. | Reminders come from the event's notification settings (calendar.events). |
| 13 | 4:05 | Open "Demo planning", **Delete event**, **Don't send**. Refresh Google Calendar: it's gone. | calendar.events (write): deleting an event. |
| 14 | 4:20 | Open Settings › Accounts › **Remove** for the demo account. Then show the privacy page <https://getdayflower.com/privacy.html>. | Removing the account deletes its data from this PC. Data goes only between Google and the user's PC. |

### After recording

1. Upload to YouTube as **Unlisted**, titled "Dayflower – Google OAuth verification demo".
2. Paste the link under Google Auth Platform › Data access › Demo video › YouTube link, and save.
3. Once the brand is verified: Verification Center › **Prepare for verification**, check the details, and submit.
   Google usually replies within a few business days, by email to the developer contact address.
4. Uninstall the DayflowerDemo test install (Windows Settings › Apps).
