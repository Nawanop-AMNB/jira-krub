# jira-krub

A terminal app for the daily Jira worklog chore.

Every workday has to end with 8h logged in Jira. Doing that through the
web dialog, ticket by ticket, is slow and easy to forget. jira-krub keeps the
whole routine in one keyboard-driven screen: see which days are short, stage
entries through the day, push them in one batch, and jump to the tickets
assigned to you without opening a browser tab first.

Single user, single Jira site — Jira Cloud or self-hosted Jira Server / Data
Center — native worklogs (no Tempo). Spec: [SPEC.md](SPEC.md).

## Install

No Rust needed. macOS (Apple Silicon / Intel) and Linux (x86_64 / arm64):

```bash
curl -fsSL https://raw.githubusercontent.com/Nawanop-AMNB/jira-krub/main/install.sh | sh
```

Puts `jira-krub` and the short alias `jrk` in `~/.local/bin`. Rerun the same
line to upgrade. `JIRA_KRUB_VERSION=v0.3.1` pins a release,
`JIRA_KRUB_INSTALL=/some/dir` changes the target.

From source: `cargo install --path .` (installs both names).

Uninstall:

```bash
curl -fsSL https://raw.githubusercontent.com/Nawanop-AMNB/jira-krub/main/uninstall.sh | sh
```

Removes the binary and the alias, keeps your config and state so a reinstall
resumes where you were. Add `-s -- --purge` after `sh` to delete the config
(including the saved token or password) and the local state as well.

## First run

```bash
jrk
```

The connect screen asks for the Jira site and how to sign in. `Sign in
‹ … ›` is picked from the site for you (`*.atlassian.net` = Cloud, anything
else = Server / DC with a personal access token); ←/→ (or a click on it)
cycles it, and the form shows only the fields that choice needs:

| Sign in | Fields |
|---|---|
| Jira Cloud · API token | email + API token (https://id.atlassian.com/manage-profile/security/api-tokens) |
| Server / DC · Personal access token | token only (Jira → Profile → Personal Access Tokens; sent as `Authorization: Bearer`) |
| Server / DC · Username + password | your Jira login (not necessarily an email) + password |

A self-hosted site can be on its own subdomain (`https://jira.corp.com`) or
under a context path (`https://corp.com/jira`; a pasted
`…/jira/browse/OPS-1` keeps `/jira`).

`Test connection` calls `/myself`; `Save & start` writes the config and opens
the main screen. `JIRA_API_TOKEN` in the environment overrides the saved token
of the account in use (API token, PAT or password, whichever the sign-in uses).
The `Account` field names the connection; leave it empty to name it after the
site (`acme.atlassian.net` → `acme`).

What ends up in `[connection]` (plus `name = "…"`):

```toml
# Jira Cloud
base_url = "https://company.atlassian.net"
deployment = "cloud"
email = "you@company.com"
api_token = "…"

# Server / DC, personal access token (no username = PAT, sent as Bearer)
base_url = "https://corp.com/jira"
deployment = "server"
api_token = "…"

# Server / DC, username + password
base_url = "https://jira.corp.com"
deployment = "server"
username = "jdoe"
api_token = "…"     # the password
```

A config written before `deployment` existed still loads: the kind is taken
from the host and `email` is read as the username.

Files:

| what | where |
|---|---|
| config (mode 600) | `~/.config/jira-krub/config.toml` — `[connection]` (account in use), `[accounts.<name>]` (other saved accounts), `[global]`, `[year.YYYY]` |
| local state (staged entries, watchlist) | `~/.local/share/jira-krub/state.json` — kept separately per site + account |

### Several Jira accounts

`A` on the main screen (or Settings → `Jira accounts…`) lists every saved
account:

```
┌ jira-krub · accounts ──────────────────────────────────────────────────────┐
│  ○ acme        acme.atlassian.net · me@example.com               Cloud       │
│  ● corp-cloud  corp.atlassian.net · me@corp.com                  Cloud       │
│ ▶○ onprem      jira.corp.com · personal access token             Server / DC │
│                                                                              │
│  [ Use ]  [ + Add ]  [ Edit ]  [ Delete ]                                    │
└──────────────────────────────────────────────────────────────────────────────┘
 Enter use · a add · e edit · d delete · ↑↓←→ move · Esc back
```

Move with the arrows: `↓` past the last account lands on the buttons,
`←`/`→` pick one and `Enter` presses it for the selected account (`↑` goes
back to the list); the hotkeys below do the same.
`Enter` (or a double-click) switches to an account without retyping its
token; `a` adds one through the connect form (tested before it is saved, then
used); `e` edits one (renaming or new token) without switching to it; `d`
deletes a saved account after a confirm, but not the one in use. Every account
keeps its own staged entries and watchlist: switching brings that account's
back, and the state file keeps a deleted account's data in case it is added
again. With more than one account saved, the main screen shows the account
name next to yours and the footer shows `A accounts`. Switching is refused
while a push is running.

```toml
[connection]            # the account in use
name = "corp-cloud"
base_url = "https://corp.atlassian.net"
…

[accounts.onprem]       # every other saved account, same keys
base_url = "https://jira.corp.com"
deployment = "server"
api_token = "…"
account_id = "JIRAUSER10100"
```

## Screens

### Main screen — two tabs

`Tab` switches between them. The app opens on **My Tasks**.

**My Tasks** — everything assigned to you that is not done, grouped by Jira
status (in-progress statuses first, then to-do). Read-only: it is for finding
work, not logging it.

```
  My Tasks   Worklogs                                                Nawanop K.

┌ my tasks · 8 ────────────────────────────────────────────────────────────────┐
│ 🔍  type to filter                                                           │
│ ─ In Progress (assigned to me: 3) ──────────────────────────────────────────│
│▶  KAN-12    Fix auth token expiry               due Fri 19 Sep  updated today│
│   KAN-9     Refactor worklog sync               due today       updated 1d ago│
│ ─ To Do (assigned to me: 4) ────────────────────────────────────────────────│
│   KAN-14    Migrate config                      overdue 2d      updated 2d ago│
└──────────────────────────────────────────────────────────────────────────────┘
 Enter open in Jira · ↑↓ move · / filter · r sync · Tab worklogs · , settings · q quit
```

`Enter` opens the issue in your browser (`<site>/browse/KEY`). `↑` from the
first row lands in the filter box; typing filters at once, `Ctrl+U` clears.
Due dates show as `due today`, `due Sat 19 Sep` (this week), `due 30 Sep`, or
`overdue Nd`; overdue and today are highlighted.

Sub-tasks (teams often log work on "Dev"/"Review"/"QA" instead of the parent
card) nest under their parent within each status group: the parent gets a
dim `▸N`, a child renders indented (`↳`) below it; if the parent itself
isn't assigned to you, a dim row carries its key and summary instead.
`Enter` on a child opens the child's own issue. An assigned card's own open
sub-tasks are nested the same way, even when they aren't assigned to you.

**Worklogs** — one row per day of the week: progress bar (`█` pushed, `▓`
staged), pushed hours, status, `+Xh staged`. Green means Jira has it; staged
work never counts toward the target, so a forgotten push cannot look done.

```
  My Tasks   Worklogs                                                Nawanop K.

 jira-krub   ◀ 07 Sep   [ 14 Sep → 20 Sep ]   21 Sep ▶
┌ week ────────────────────────────────────────────────────────────────────────┐
│   Mon 14   ████████████████████████  8h        ✓                             │
│ ▶ Wed 16   ██████████████████░░░░░░  6h15      need 1h45      +2h staged     │
│   Thu 17   ░░░░░░░░░░░░░░░░░░░░░░░░  0         empty                         │
│   Fri 18   ────────────────────────  –         future                        │
│   Sat 19   off · Songkran                                                    │
└──────────────────────────────────────────────────────────────────────────────┘
 Enter open day · a add · x day off · p push · ←→ week · t today · r sync · Tab tasks · , settings · q quit
```

`Enter` opens the day, `a` stages an entry through the popup, `x` adds or
edits a day off on the selected day, `p` pushes the week, `←→` move a week,
`t` jumps to today. Days off and non-workdays show `off` and drop out of the
weekly target.

The `x` popup has `date` and `name` fields and `[ Save ]` / `[ Cancel ]`
buttons, plus a red `[ Delete ]` when the day already is a day off. `↑↓`
move between rows, `←→` move the cursor (or between buttons), `Tab` cycles,
`Enter` on a field moves on and on a button presses it, `Esc` closes.
A blank name saves as `day off`.

### Day view — tickets | prepare logwork

Left: your tickets (watchlist, assigned, recently logged) with a search box.
Right: the entries staged for that day, plus what is already in Jira. A
sub-task's ticket reads `KAN-12 → 15` (parent → child), and a `!` before it
flags an entry whose time overlaps another.

- Tickets: type to filter locally, Jira search after 300 ms for ≥ 2 chars.
  A key (`KAN-12`) is looked up directly, so it is found however old it is,
  followed by keys starting with it in number order (`KAN-1` → `KAN-1`,
  `KAN-10`, `KAN-11`, …); `KAN` lists the project; anything else is a
  text search.
  `Space` / double-click / drag stages 1h at 09:00 (both configurable),
  `Enter` opens the popup with start, duration, title and description,
  `w` toggles the watchlist.
- Prepare: `Enter` walks the row cell by cell (start → duration →
  description), or jump with `s` / `d` / `n`. First key replaces, `↑↓` step
  15 min, `Esc` reverts, `⌫`/`Del` remove, `p` pushes the day.
  Description is multi-line: `Ctrl+Enter` / `Shift+Enter` in terminals with
  the Kitty keyboard protocol (Ghostty, kitty, WezTerm, iTerm), `Ctrl+J`
  anywhere.
- Rows already in Jira (below the `in jira` divider) are editable: an edit
  marks them `~`, `⌫` marks `✗` for deletion (again to undo). The next push
  sends them as PUT / DELETE in the same batch.
- `[` `]` previous / next day, `←` `→` switch pane, `Esc` steps back.
- Sub-tasks nest the same way in every section of the tickets pane; only
  parent cards are ever watched — staging or pressing `w` on a sub-task
  resolves to and watches its parent instead, which then lists that
  sub-task nested under it in the watchlist. The "jira" search section
  additionally shows a result's own open sub-tasks (up to 5, `… +N more`
  expands in place) and groups several sub-task hits of
  the same parent under one head. The "mine" section does the same for an
  assigned card's own open sub-tasks, with no extra request; "logged
  recently" never expands them. The prepare pane's title column reads
  `child · parent summary` for a staged sub-task.

Durations use Jira grammar: `2h`, `1h30m`, `90m`, `1d`. Unit required, no
decimals, snapped to 15 min. Worklogs are sent with `adjustEstimate=leave`,
so remaining estimates are never touched.

### Settings (`,`)

`Tab` switches **Global** (hours per day, workdays, default start, quick-stage
duration, history lookback, auto-watch, Jira accounts) and **Year** (`[` `]`
or `←→` pick the year; target override, days off). `↑↓` walk fields,
`Enter` opens a field, `Enter` commits, `Esc` reverts, `Ctrl+S` saves.

### Key conventions

- `Tab` only ever switches tabs.
- `↑↓` walk rows; `Enter` opens a field for typing and commits it; `Esc`
  reverts one step. Search and filter boxes are the exception: they sit on
  the top row of their list, `↑` walks into them, typing filters at once.
- `←→` never change the day inside the day view.
- `q` quits; with staged entries it asks first. `Ctrl+C` twice force-quits.
- Mouse works everywhere: click rows, cells, tabs, arrows and footer hints;
  wheel scrolls; drag a ticket onto the prepare pane. Native text selection
  needs Shift+drag.
- Thai, CJK and other non-ASCII text is measured in terminal columns, so the
  cursor and columns stay aligned.

## How it talks to Jira

- Sync is windowed: the visible week plus the current week, minus a
  configurable lookback. Two JQL searches (assigned-to-me, and my worklogs in
  the window) with embedded worklogs, plus one request per watchlist ticket.
  Roughly five to six requests regardless of ticket age. The assigned list
  is handed to the UI as soon as its search returns (My Tasks fills in
  under a second); the watchlist and history legs then run concurrently,
  at most four requests in flight.
- Push sends `POST` / `PUT` / `DELETE` per entry, keeps going after a failure
  and shows the Jira error inline on the row. Only the failed rows retry.
- Rows are reconciled against Jira after every sync, so edits made in the web
  UI show up too. A logged row on an issue the sync didn't list is checked
  against Jira on its own, so a row that isn't the current account's never
  lingers in the summary.
- Cloud and Server / DC differ on the wire, and the gateway follows the saved
  `deployment`:

  | | Jira Cloud | Server / Data Center |
  |---|---|---|
  | API | `/rest/api/3` | `/rest/api/2` |
  | Search | `/search/jql`, paged by `nextPageToken` | `/search`, paged by `startAt` |
  | "Me" / worklog author | `accountId` | user `key` (or `name`) |
  | Worklog comment | ADF document | plain text |
  | Auth | Basic `email:api_token` | Bearer PAT, or Basic `username:password` |

## Architecture

Clean architecture, feature-first TUI:

```
src/domain/          pure rules, no IO: Entry, Ledger (entries + watchlist keys),
                     Week / DaySummary / WorkCalendar, Issue (+ due / updated
                     labels), duration, StartTime, SiteUrl parsing (+ context
                     path) and Deployment (Cloud / Server).
src/application/     ports (JiraGateway, StateStore, ConfigStore, UrlOpener),
                     Config, and use cases: sync, push, search, test_connection.
src/infrastructure/  adapters: HttpJiraGateway (reqwest; REST v3 on Cloud, v2 on
                     Server / DC), JsonStateStore,
                     TomlConfigStore, SystemUrlOpener, Worker (threads + mpsc).
src/tui/             ratatui shell: App (state + dispatch), Action enum,
                     HitRegistry (mouse hit-testing), widgets (TextInput, tab
                     bar, width-aware text helpers) and one folder per feature
                     under features/: connect, week, tasks, day, entry_form,
                     push, settings — each split into model / update / view.
src/main.rs          composition root.
```

Dependencies point inward only: `tui → application → domain` and
`infrastructure → application → domain`. Persistence goes through DTOs, so the
domain never derives serde. The TUI never spawns processes or touches the
network directly; it goes through the ports.

## Development

```bash
cargo test                                  # ~400 tests: domain, adapters, TUI reducers
cargo clippy --all-targets -- -D warnings
cargo run --release
```

TUI tests drive a real `App` against a fake gateway and render into a test
backend, so key bindings, layout and mouse hit-testing are covered without a
terminal. Gateway tests run each request against a throwaway loopback HTTP
server, once per deployment, and check method, path, query, auth header and
body. A plain `http://localhost` / `http://127.0.0.1` site is accepted so a
fake Jira can be used for manual runs.

Releases: bump `version` in `Cargo.toml` (a "Release x.y.z" commit) and merge
it into `main`. `.github/workflows/release.yml` sees a version with no tag
yet, builds the four binaries, and publishes the GitHub release the installer
reads, creating the `vx.y.z` tag on that commit. A `v*` tag pushed by hand
still releases too, but must match `Cargo.toml`; the workflow can also be
re-run from the Actions tab (`workflow_dispatch`).

## License

MIT. See [LICENSE](LICENSE).
