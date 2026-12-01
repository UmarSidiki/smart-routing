# UX overhaul design

Goal: make Smart Routing easy and pleasant for every kind of user, look professional, and explain itself. Python and PyQt6 only. No new dependencies.

## What you asked for, and what I assumed

You said: easier, more professional, the best experience from every angle, useful for all types of users, "some magic", and proper text and guides for all types of users. You approved this design with everyday users first (Home and guides), then the technical screens, then the extras.

Assumptions (tell me if any is wrong):

- The main users are people on a Linux desktop who do not know networking words. Power users stay served, under Advanced.
- Everything people read is plain English, in the project's own words ([CONTEXT.md](../../CONTEXT.md)).
- One main action per screen. The command line, `--json` output and config keys do not change.
- "Magic" means small, useful surprises that remove work: the app notices things and offers the next step. It does not mean animation for its own sake.

## What the real screens showed

I rendered the app and looked at every main screen.

- **Home:** a wide empty "Speed test" column until you test; an empty lower half; "Kept for proxy" is cryptic; the IPv6 box uses a word most people do not know and its button does not say what it does; speeds are small and there is no combined number.
- **Connection details:** two red crosses ("A network safety setting is not set for sharing") on a working system; an unplugged adapter listed; a large blank area; technical columns for everyone.
- **Check and repair:** six equal buttons, so no clear main action; "Is it working?" and "Check again" overlap; raw file paths; a huge empty result box.
- **Settings:** one long form with jargon (`socks5`, `tun0`); no sign of unsaved changes.
- **Setup guide:** clean, but thin, and nothing follows it.
- **Everywhere:** no help, and no writing aimed at different kinds of users.

## How it is delivered

Four phases are too much for one plan. Each phase gets its own plan, is built and reviewed on its own, and leaves the app working. I would plan Phase 1 first, then Phase 2, then Phases 3 and 4.

## Principles

1. **Answer first.** One sentence says whether it works and what to do.
2. **Show, do not tell.** A picture of where your traffic goes beats a table.
3. **Details one click away,** never in the way.
4. **Every warning explains itself** and offers one clear fix.
5. **Calm when things are fine.** Loud only when needed.
6. **Same words everywhere.** Words come from `plain.py` and the glossary, once.
7. **Works for everyone:** keyboard use, screen readers, light and dark themes.

## Phase 1: Home becomes a live picture

- **Header:** the main switch, one personal status sentence ("Your Wi-Fi and your proxy are working together"), and a Help button.
- **Together right now:** one big number (the sum of live speeds) and a small 60-second sparkline. The history is kept in memory only.
- **Flow view:** your computer on one side and each way out on the other. Bars show each connection's live share of traffic, with its name, speed and a status chip. A connection that only carries the proxy is joined to the proxy tunnel as one entry: "Proxy, through Phone (USB)". This also explains the three rows people see today.
- **Table:** it stays, because shares are edited there. The empty speed-test column appears only after a test. Status becomes chips, not coloured words.
- **Warnings** are rewritten in plain words. The IPv6 one becomes: "Some websites may not use your proxy. Your phone's cable has an internet address of a newer kind, so those sites go around the proxy." Its buttons are "Turn it off for this cable" and "What does this mean?".
- **Empty states:** with no connection, a friendly note and three steps. Nothing is left blank.

Done when: every sentence comes from one source, the flow view and sparkline have tests, and the screenshots show no empty stretch.

## Phase 2: Help and guides for every kind of user

- A **Help** menu on Home: Quick start, Guides, "What do these words mean?", Report a problem (the redacted `smart-routing report`, copied for pasting), About.
- A **guide viewer** inside the app (Qt's built-in rich text, no web). Guides, each with: what you need, steps, how to tell it worked, and what to do if not.
  - Getting started (everyone)
  - Wi-Fi plus Ethernet
  - A phone plugged in by USB
  - A proxy (a phone, another computer, a server)
  - Something is slow or not working
  - For power users (command line, shares, the files)
- **"?" help** beside Share, Sharing and Proxy link, linking to the glossary page.
- **"Why am I seeing this?"** on each warning, opening the matching guide section.
- After first setup, an optional 30-second tour (three callouts).

Done when: each guide is tested for plain language (short sentences, none of the words the project bans on Home), every link in the app opens a real guide section, and the guides live in one module that a future translation can use.

## Phase 3: calmer technical screens

- **Check and repair:** a result card first ("Everything looks fine", or "3 things need attention"). One main button, "Fix everything". "Preview", "Guided setup" and "Remove Smart Routing" move into a menu. The checklist is grouped (Software, Files, Connections). File paths sit under "Show details". The huge result box goes.
- **Connection details:** unplugged adapters are hidden unless asked for. The two red crosses become one calm note with a fix button: "Two network settings are not set up for sharing yet. Setup sets them."
- **Settings:** three tabs (Proxy, Alerts and checks, Speed test). A Save bar that shows "Unsaved changes". Technical fields (type, tunnel name) go under "Advanced".

Done when: each screen has one obvious main action, and nothing technical shows by default.

## Phase 4: a little magic

- **Tips for you** on Home: at most two suggestions at a time, from a small rules module that is easy to test. Examples:
  - A phone or cable is plugged in and a proxy answers: "Use your phone's data? Find my proxy."
  - One connection is much faster than another: "Give Wi-Fi a bigger share? Balance by speed."
  - A connection is paused: why, and that it comes back by itself.
  - The protected copy is missing or out of date: "Update system files."
  
  Tips can be dismissed, and the app remembers (in your own state folder).
- **A "Looks good" moment** after setup and after the first time two connections are shared, with a real number from the speed test ("Together 19 Mbps, your best single connection 8 Mbps").

Done when: every tip has a test for when it shows and when it must not.

## What stays the same

- Commands, flags, `--json` output, config keys, file names.
- Routing behavior. This is a presentation change.
- The rules in AGENTS.md: plain words, one main action per screen, the proxy is optional.

## Not in this design

A tray icon, a theme engine, translations (new text is kept in single modules so they can be added later), and animation beyond bar fills.

## How it will be tested

- Logic that decides what to show (the tips, the flow data, the guide text) lives in small modules with ordinary tests.
- GUI tests run offscreen, as the current ones do.
- A script renders every screen to an image so a person can look at it. It is a tool, not a test.
- Language checks: guides and Home text are scanned for banned words and long sentences.
- Nothing new is installed, and nothing touches the network.

## Risks

- Custom-drawn widgets (the flow view, the sparkline) are small but need care on high-DPI screens and dark themes. I would draw them from the system palette.
- Moving text into single modules touches many files. The existing wording test and the full suite are the safety net.
- Phase 3 changes the layout of screens people already know. I would keep every existing action reachable.
