# Calvista

A fast native Linux calendar written in Rust that puts all your calendars in one window: Google, Outlook / Office 365 / Exchange Online, iCloud, Yahoo, GMX, Nextcloud, ownCloud, Synology, mailbox.org, Fastmail, any CalDAV server, ICS subscription links, and calendars stored only on your computer.

## Features

- **Views:** Day, Week, Month, Year, List (agenda) and Tasks, with week numbers everywhere; the Week view can show 7 days, the work week (Mon–Fri) or 3 days (Settings → General)
- **Events:**
  - add, edit, delete and duplicate
  - drag events to move them, and drag the bottom edge to change their length (Day/Week); drag events to another day in Month view
  - **Quick add:** type "Lunch with Sam tomorrow 1pm at Café Roma for 90 min" and Calvista fills in the date, time, length and place
  - Undo (Ctrl+Z)
  - repeating events, with edits to one occurrence or the whole series
  - several reminders per event
  - a time zone for each event
- **Invitations:**
  - invite people and check whether they're free (Google, Microsoft 365, Exchange, and CalDAV servers that share free/busy times, such as iCloud and Nextcloud)
  - answer invitations with Yes / Maybe / No
  - new invitations arrive within a minute with a desktop notification that has Accept / Maybe / Decline buttons
- **Video calls:** one click adds a Google Meet or Teams link, and a **Join** button appears for Meet / Teams / Zoom / Webex links
- **Background:** runs from the **system tray**, so closing the window keeps reminders and invitations coming, and can **start at login**
- **Sticky notes:** a Notes board in Calvista (five paper colors, pin to top, Undo delete, saved as you type) and two desktop widgets: **Calvista Sticky Note** (one note per widget, drawn as the paper note; add it as often as you like, or press ❐ on a note in Calvista to put that note on the desktop) and **Calvista Notes** (all notes in one panel)
- **Morning summary:** an optional notification at the time you choose listing the day's events and tasks due (Settings → General)
- **Starts at login:** the installer turns this on (Calvista waits in the tray, no window); turn it off in Settings → General and later installs leave it off
- **Working hours:** hours outside your working day, and weekends, are shaded in Day and Week views (Settings → General)
- **Tasks:** local lists, CalDAV tasks (Nextcloud, iCloud and others), Google Tasks, Microsoft To Do and Exchange (Outlook) tasks
- **Calendars:** create, rename and delete them on Google, Outlook, Exchange and CalDAV servers; every calendar in an Exchange mailbox syncs, with notes and invitees
  - **Holidays:** add the public-holiday calendar for your country (Add account → Holidays)
  - **Birthdays:** Settings → Import → *Birthdays from contacts (.vcf)* makes a yearly "Birthdays" calendar
  - a newly added account becomes the default calendar for new events, so events go to the server rather than the local calendar
- **Colors:** 170 colors for each calendar and each event (event colors sync to Google and CalDAV), plus a filter by color
- **Look:** 13 ready-made themes (Classic gray, Light, Dark, Black, Slate, Ocean, Forest, Sunset, Dunes, Night sky, Aurora, Lavender, Rose); fine-tune light/dark, accent, menu, window and text colors; six built-in background pictures or your own; optionally limit events to chosen colors (for example only light blue and purple)
- **Languages:** English, Deutsch, Français, Italiano, Español, Català, Nederlands, Português, 中文, 日本語, 한국어, हिन्दी
- **Plasma widget:** "Calvista Agenda" for the desktop or panel
- **Printing:** Day, Week, Month, Year and List views (Ctrl+P)
- **Offline:** everything is cached locally, and changes made offline upload at the next sync
- **Sharing:** copy as text, WhatsApp, e-mail, or save as an .ics file, plus .ics import and export
- **Keyboard shortcuts:**
  - ←/→ previous/next · T today · D W M Y L K views · N new event
  - Ctrl+F search · Ctrl+Z undo · Ctrl+P print · Esc close

## Install on CachyOS / Arch

```sh
sudo pacman -S --needed rust base-devel
./install.sh          # builds and installs to ~/.local (app menu entry included)
```

or as a system package: `makepkg -si`.

If you received a prebuilt `calvista` binary next to `install.sh`, the script installs it without building.

Data is kept in `~/.local/share/calvista/`. Passwords and sign-in tokens go to KWallet / GNOME Keyring through the Secret Service API. If no keyring is running, they are stored in the database, which only your user can read.

## Adding accounts

Click **+** next to "Calendars" (or Settings → Accounts → Add an account).

| Provider | What to enter |
|---|---|
| iCloud | Apple ID e-mail + an **app-specific password** (account.apple.com → Sign-In and Security) |
| Yahoo | Yahoo e-mail + an **app password** |
| Nextcloud / ownCloud | `https://your-server/remote.php/dav`, user, app password |
| Synology | `https://your-nas:5001/caldav/`, DSM user and password |
| GMX, mailbox.org, Fastmail | Server is pre-filled; e-mail + (app) password |
| Other CalDAV | Any URL on the server: discovery finds the calendars |
| ICS link | Any `https://` or `webcal://` calendar link (read-only) |
| Exchange server (on-premises) | The address you use for Outlook on the web (e.g. `mail.company.com`), `DOMAIN\user` or e-mail, and your Windows password. Basic and NTLM sign-in are supported. |

### Google (one-time 5-minute setup)

Google requires each desktop app to have its own OAuth client:

1. Go to https://console.cloud.google.com/ and create a project.
2. **APIs & Services → Library** → enable **Google Calendar API** and **Google Tasks API**.
3. **APIs & Services → OAuth consent screen** → External. Add your address as a test user, then click **Publish app**. If you skip publishing, Google expires the sign-in after 7 days. Because the app is unverified, Google shows a warning when you sign in. Click "Continue".
4. **Credentials → Create credentials → OAuth client ID → Desktop app.**
5. In Calvista, choose Google, then paste the client ID and secret and click Sign in. Your browser opens. When you finish signing in, the calendars appear.

### Skip the client ID boxes (built-in credentials)

Calvista's Google sign-in keys are built into the code, so `git clone https://github.com/mrichman45/Calvista.git && cd Calvista && ./install.sh` gives you a Calvista where Google is a plain **Sign in** button, with no extra files. To use different keys (or add a Microsoft application ID), copy `oauth.env.example` to `oauth.env`, fill it in, and run `./install.sh`; values there override the built-in ones.

Once you've entered a client ID in the app, it is also remembered, and the boxes stay hidden for later accounts.

### Plasma widget

`./install.sh` installs it when Plasma is present. Right-click the desktop or a panel, choose **Add Widgets…**, and search for **Calvista Agenda**. It shows the next two weeks and opens Calvista when you click an event.

### Outlook.com / Microsoft 365 / Exchange Online

1. Go to https://entra.microsoft.com → **App registrations → New registration**.
   Supported account types: *Accounts in any organizational directory and personal Microsoft accounts*.
2. **Authentication → Add a platform → Mobile and desktop applications**, redirect URI `http://localhost`.
3. **API permissions → Add → Microsoft Graph → Delegated → `Calendars.ReadWrite` and `Tasks.ReadWrite`** (`User.Read` and `offline_access` are included by default).
4. Copy the **Application (client) ID** into Calvista and click Sign in.

Work or school accounts may need an administrator to approve the app.

## Known limits

- Some CalDAV servers (Radicale, some hosting providers) don't share free/busy times, so "Check availability" says so instead of showing times.
- To turn on Google Tasks or Microsoft To Do for an account added with version 1.1 or earlier, press **Sign in again** next to the account in Settings → Accounts.
- Testing so far:
  - Google sign-in and sync were tested with a real account. Microsoft and real Exchange servers haven't been tested yet; Exchange was tested against a simulated server with Basic sign-in.
  - CalDAV (events, tasks and calendars) was tested end-to-end against a real server.
  - The Plasma widget hasn't been tested inside a real Plasma session.

## Building and testing

```sh
cargo build --release
cargo test
# End-to-end CalDAV test against a server you control:
CALVISTA_TEST_DAV='http://127.0.0.1:5232/|user|password' cargo test live_tests -- --nocapture
```

Code layout:

- `src/model.rs`: data types
- `src/store.rs`: SQLite cache
- `src/ics.rs`: iCalendar reading and writing
- `src/recur.rs`: repeat rules
- `src/sync/`: CalDAV, Google, Microsoft and OAuth code
- `src/app.rs`: app state and logic
- `src/ui/`: views, dialogs, editor and styling
