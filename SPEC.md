# jira-krub — Product Spec

**Status:** draft v1.0 · 2026-09-17
**Owner:** ka.nawanop (sole user)
**Target:** Jira Cloud (`*.atlassian.net`) and Jira Server / Data Center
(on-prem, REST v2), native worklog dialog (no Tempo)

---

## 1. Problem Statement

Company policy requires every workday to carry **at least 8h of Jira worklogs**.
Logging through the Jira web UI means opening each ticket, clicking "Log work",
filling a modal, and repeating per ticket per day. It is slow enough that it
gets deferred, and by Friday several days are empty and must be
reconstructed from memory, git history, and the calendar.

Cost of not solving: 5–15 min/day of clicking, weekly scramble to backfill,
inaccurate logs, and the low-grade stress of knowing days are short.

## 2. Goals

| # | Goal | Measure |
|---|------|---------|
| G1 | Capture a unit of work in **under 10 seconds** without leaving the terminal | Stopwatch on `add entry` flow |
| G2 | **Zero workdays under 8h** at end of week | Week view shows no red days |
| G3 | Batch-push a full day or week of entries in **one action** | One keypress → N worklogs created |
| G4 | Backfill a forgotten day in **under 2 minutes** using git hints | Timed on a real forgotten day |
| G5 | Never leave the terminal in a broken state | Raw mode always restored, including on panic |

## 3. Non-Goals (v1)

- **Tempo support.** Company uses native Jira worklogs. Keep the Jira client
  behind a trait so Tempo can be added later, but do not build it.
- **Multi-user / team distribution.** Single user, single machine, single token.
- **Jira issue management.** No creating, editing, deleting, transitioning,
  or assigning issues. The tool only reads issues and writes worklogs. Tickets
  that are not mine are handled by the local watchlist (R2), not by changing
  anything in Jira.
- **Time tracking timers.** Entries are typed after the fact.
- **Remaining-estimate management.** Company does not use it; worklogs are sent
  with `adjustEstimate=leave` and the field is never shown.
- **Built-in holiday calendar.** Holidays are entered by hand per year in
  Settings (R16); no country calendar is bundled.

## 4. Persona

**The developer** — works across 2–5 tickets a day, sits in a terminal, has
meetings that also count toward the 8h, and sometimes logs against tickets
that are assigned to someone else (shared, ops, meeting tickets).

## 5. User Stories

Ordered by priority.

**Issue list**
- As the developer, I want the grid to show all my un-done assigned tickets by
  default, so that the things I am likely to log against are already there.
- As the developer, I want to add any ticket to a watchlist by typing its key
  (e.g. `STW-123`), even if it is not assigned to me, so that shared or
  standing tickets (meetings, support, ops) stay in the grid.
- As the developer, I want to log work against a watched ticket exactly like
  my own tickets, so that shared tickets count toward my 8h.
- As the developer, I want to remove a ticket from the watchlist, so that the
  grid only shows what I still log against.

**Capture**
- As the developer, I want to jot "1h30 on ABC-123: fixed auth bug" the moment
  I finish, so that I do not have to remember it later.
- As the developer, I want each entry to carry a multi-line description, so
  that the Jira comment is meaningful without opening the browser.
- As the developer, I want to pick the ticket by fuzzy-typing part of its key
  or summary, so that I never type a full key.
- As the developer, I want a start time that defaults to 09:00 but can be
  nudged or typed, so that the Jira timeline looks plausible when it matters.

**Review and batch push**
- As the developer, I want to see the whole week as a grid of ticket × day with
  hours per cell, so that I can spot short days instantly.
- As the developer, I want to see how many hours a day still needs to reach 8h,
  so that I can fill the gap precisely.
- As the developer, I want to edit or delete a local entry before it is sent,
  so that I can fix mistakes cheaply.
- As the developer, I want to push all pending entries for a day or a week in
  one action, so that logging is a single end-of-day habit.
- As the developer, I want a clear pushed / pending / failed state per entry,
  so that I never double-log or silently lose one.

**Backfill**
- As the developer, I want to log against any past date, so that I can fill a
  missed day.
- As the developer, I want the tool to suggest tickets for a past day from my
  git commits and branch names, so that I do not have to remember.
- As the developer, I want to repeat yesterday's entries onto today (or a
  standing entry like "daily standup 15m"), so that recurring work is free.

**Edge cases**
- As the developer, I want a Jira error (401, 404, network) to be shown with
  the failing entry kept as pending, so that I can retry without retyping.
- As the developer, I want the app to work read-only when offline (last known
  state), so that I can still queue entries.
- As the developer, I want weekends excluded from the 8h check.
- As the developer, I want a typo'd watchlist key (`STW-99999`) to be rejected
  with a clear message, so that the grid never shows a ghost row.

## 6. Requirements

### P0 — Must have

**R0. First-run setup screen**
- Shown when no config exists, or when startup auth returns 401/403
  (prefilled, with "token rejected"). Network failure on startup does **not**
  open setup; main opens in offline mode with last state.
- Fields (`↑`/`↓` order): Jira site, Sign in, email / username (hidden for a
  PAT), token; buttons
  `[ Test connection ] [ Save & start ] [ Quit ]`. Enter on a field tests,
  on a button activates. Tab does nothing.
- **Site**: free-form URL, custom domains allowed. Rules: must be `https://`
  (typed without scheme → auto-prefixed; `http://` → red "must be https");
  host `[a-z0-9.-]` with at least one dot, optional port. On
  `*.atlassian.net` everything after the host is stripped
  (`https://x.atlassian.net/browse/A-1` → `https://x.atlassian.net`). On any
  other host a context path is kept up to the first Jira page segment
  (`browse`, `secure`, `projects`, `rest`, …) or page name (`*.jspa`):
  `https://corp.com/jira/browse/A-1` → `https://corp.com/jira`. Trailing slash
  stripped. Hint line shows `e.g. company.atlassian.net · jira.corp.com ·
  corp.com/jira`.
- **Sign in**: one selector `‹ … ›` over three choices — `Jira Cloud · API
  token`, `Server / DC · Personal access token`, `Server / DC · Username +
  password`. ←/→ or Enter cycle it while focused (hint bar shows `←→
  sign-in method`); clicking `‹` / the value / `›` cycles too; walking the
  text fields skips it. Follows the site (`*.atlassian.net` → Cloud, else
  Server PAT, marked "(from site)") until picked by hand; a saved config
  keeps its own.
- **Email / Username**: Cloud — `Email`, basic `x@y.z` check. Username +
  password — `Username`, required, no spaces. PAT — row hidden (left blank so
  the box keeps its height) and skipped by ↑/↓; a username typed under
  another choice is kept in the form but not sent or saved.
- **Token**: masked with `•`; paste supported (bracketed paste); `Ctrl+U`
  clears; never echoed or logged. Label and hint follow the choice: `API
  token` + `id.atlassian.com/manage-profile/security/api-tokens`; `Token` +
  `Jira → Profile → Personal Access Tokens → Create token`; `Password`.
- **Auth on the wire**: Cloud — Basic `email:api_token`. Server / DC with no
  username — `Authorization: Bearer <PAT>`; with a username — Basic
  `username:password`.
- **Test connection**: background `GET <site>/rest/api/{3|2}/myself` (3 on
  Cloud, 2 on Server / DC). Result line: `✓ signed in as <displayName>` or
  `✗ 401 unauthorized — <check email and API token | personal access token
  rejected or expired | check username and password>` / `✗ site not found` /
  `✗ 404 — …` (Cloud on a non-Atlassian host suggests picking Server / DC) /
  `✗ network`. Offending field turns red.
- **Save & start**: runs the test if not yet green; saves only on `✓`. Writes
  `~/.config/jira-krub/config.toml` with mode `600`, then enters main and
  starts sync. **Quit** writes nothing.
- Settings reachable later from main via `,` — same form, prefilled, token
  shown as `••••` unless retyped.
- AC: paste `https://acme.atlassian.net/jira/software/projects/X` into site,
  valid email and token, Enter → `✓ signed in as …`, config written with
  `base_url = "https://acme.atlassian.net"`, main screen appears.

**R1. Main screen — week summary (days only)**
- One row per day Mon–Sun. No ticket columns on this screen.
- Row shows: day label, progress bar (`█` pushed, `▓` staged), **pushed**
  hours, status word, and `+Xh staged`. **Status and `need` come from pushed
  hours only** — green means Jira has it, so staged-but-forgotten work can
  never look done. Status: `✓` green pushed ≥ target · `need Xh` yellow ·
  `empty` red on past workday · `future` dim · weekend blank.
- No global "staged not pushed" warning: pending work is visible per day
  row (`+Xh staged`) and in the day view; that is enough (decided
  2026-09-17, removed in 0.3.0).
- Header: `◀ prev-week  [ 14 Sep → 20 Sep ]  next-week ▶`, week total vs
  weekly target.
- The week summary is the **Worklogs** tab of the main screen (R17).
- Keys: `←/→` or `[`/`]` shift week · `t` current week · `j/k` select day ·
  `Enter` open day view · `a` stage entry on selected day · `x` add / edit /
  delete a day off on the selected day · `p` push week.
- AC: with Mon–Tue at 8h pushed and Wed at 6h15 (2h staged), rows read
  `8h ✓`, `8h ✓`, `6h15 need 1h45 · 2 staged`.

**R2. Issue list = "work for me" + watchlist**
- Default JQL: `assignee = currentUser() AND statusCategory != Done`,
  overridable in config.
- **Watchlist**: a local list of issue **keys only** (any assignee, any
  status). Always included in the grid, listed first, marked `*`. Persisted
  in the state file. Titles are never cached locally: they come from the
  Jira search result at the moment of watching and are re-fetched on every
  sync; offline the row shows the key with `(offline)`.
- Watchlist rows are first-class: add entry (R4), day view (R5), and batch
  push (R6) work on them exactly as on assigned issues. Jira allows logging
  work on any issue you can view, regardless of assignee.
- Add: type the key (`STW-123`) or a keyword in the day-view search box
  (R4); `w` on a Jira result adds it, or staging an entry on it adds it
  automatically. The issue is fetched, so unknown keys never get a row.
  Adding a key already in the default list is a no-op with a message.
- Remove: key on a highlighted watchlist row. Only removes from the local
  list; nothing changes in Jira. Existing entries against that issue are kept.
- Issues that have my worklogs in the visible week but are neither assigned
  nor watched still appear (history is never hidden), grouped last and dimmed.
- Order: watchlist → assigned (by updated desc) → other-with-worklogs.
- **Sub-task nesting** (phase 1): teams log work on sub-tasks ("Dev",
  "Review", "QA") rather than the parent card, so sub-tasks render indented
  under their parent wherever issues are listed (My Tasks, the day view,
  Jira search results), never crossing a section/group. If the parent is
  also in the list its row gets a dim `▸N` (N children); if not, one dim,
  non-selectable row carries the parent's key and summary instead, so a bare
  "Dev" still shows what it is about. `Issue.matches` also matches on the
  parent's key/summary, so filtering a sub-task by its parent's text works.
- **Mine's own sub-tasks** (phase 1b): the assigned search also asks Jira
  for each card's open/done children, so an unassigned sub-task of an
  assigned card nests under it in `mine` and My Tasks without any extra
  request — the history search does not ask for this and never expands.
  Capped at 5 children per card in the day view with the same `… +N more`
  expansion as the jira section; no cap in My Tasks.
- **Only parent cards are watched** (phase 1c): a sub-task is never added to
  the watchlist — `w` on one, or staging one, resolves to and watches its
  parent instead, and the watchlist then lists that card's own open
  sub-tasks nested under it (the per-key `get_issue` fetch asks for
  `subtasks` too, for any watched card, not just assigned ones). A legacy
  watchlist entry on a sub-task's own key migrates to its parent the next
  time `w` is pressed on it.
- **Parent cards stay stageable** (decided 2026-10-02): a card with
  sub-tasks can still be staged on directly; nothing redirects or blocks it.
  Whether Jira accepts a worklog there is the site's rule, surfaced on push.
- AC: watch `OPS-7` (assigned to someone else); after restart and refresh it
  is still in the grid at the top with its summary.
- AC: add a 1h entry on `OPS-7` and push; Jira shows the worklog under my
  name and the grid cell shows `1h`.

**R3. Local entry model (drafts)**
- Entry = { id, issue_key, date, start_time, seconds, description, state,
  jira_worklog_id?, error? }. Description is multi-line: each non-empty
  line becomes one Jira comment paragraph, and a synced comment comes back
  one paragraph per line.
- `state ∈ { pending, pushed, failed }`.
- Persisted at `~/.local/share/jira-krub/state.json` (XDG data dir) together
  with the watchlist; written atomically on every change.
- **Per connection.** Entries and watchlist belong to one site + account
  (`profiles["<site>#<who>"]`, where `<who>` is the lower-cased email /
  username, or `id:<account id from /myself>` for a PAT). Switching to another
  account (Accounts screen, R16) stores the current account's state, loads
  the other one's (empty if new), drops everything fetched for the old
  account, and ignores replies still in flight for it; switching back
  restores it. Refused while a push is running. A single-account (v1) file is
  adopted by the first connection that opens it and rewritten as v2.
- Pushed entries keep their Jira worklog id, are never re-pushed, and can be
  edited/deleted remotely (P1).
- AC: kill the process mid-session; on restart all pending entries and the
  watchlist are present.

**R4. Day view — tickets | prepare logwork**
- Opened with Enter on a day. Title bar: date, staged hours, pushed hours,
  remaining to target. `←/→` move day without leaving the view. Esc → main.
- **Left pane: tickets.** Search box on top, then watchlist rows (`*`), then
  my un-done tickets (R2).
  - Typing in the search box filters the local list instantly.
  - After **300 ms** idle with ≥ 2 chars, a background Jira search runs:
    project-like input (`KAN`) → `project = KAN OR text ~ "KAN*"`;
    key-like input (`KAN-1`) → `GET /issue/KAN-1` for the exact key, in
    parallel with `project = KAN ORDER BY updated DESC` (50) for keys starting
    with it; anything else → `text ~ "<q>*"`. Jira's text search never matches
    keys, and `key = …` inside JQL fails the whole query when that issue
    doesn't exist (e.g. while still typing), hence the separate lookup; a 404
    just means no exact hit. Unknown project → JQL error → the exact hit
    alone, or else a silent fallback to text search. Results ranked exact key
    → keys starting with the query in number order (`KAN-1`, `KAN-10`,
    `KAN-11`, …, `KAN-100`) → rest, top 5. Results appear in a
    "jira" section below the local rows with a spinner while loading. Stale
    responses (older request id) are dropped. Same query is cached for the
    session. Esc clears the search.
  - `Space` / double-click / drag-to-right = **quick stage**: entry created
    on the right with duration `1h`, start `09:00`, empty title. No popup.
    Focus stays on the tickets pane so several tickets can be staged in a
    row; the prepare cursor is left on the newest row. Day changes only via
    `[` `]` or the `◀ ▶` in the title — arrows never change the day, so a
    stray keypress can't land entries on the wrong date. `←`/`→` switch pane.
  - `Enter` = stage via popup (R5) when details are known now.
  - Staging a ticket from the "jira" section also adds it to the watchlist.
  - `w` toggles the highlighted ticket on/off the watchlist. Same ticket
    can be staged more than once.
  - Sub-task nesting (R2) applies to every section. The "jira" section also
    expands a result's own (non-done) children even when they aren't
    separate hits, or shares one head across several sub-task hits of the
    same parent; capped at 5 children per group with a selectable
    `… +N more` row that expands it in place (Enter/Space/double-click),
    reset when the search query changes. Staging a sub-task watches its
    parent, never the sub-task itself (R2 phase 1c). `mine` expands the same
    way, from each assigned card's own open sub-tasks (R2 phase 1b);
    `history` never does.
- **Right pane: prepare logwork (staged entries for this day).**
  - Columns: start · duration · ticket · **title** (issue summary from Jira,
    read-only — for a sub-task, `child · parent summary`, e.g.
    `Dev · Fix auth token expiry`) · **description** (the worklog comment, editable). Pending rows first (marker
    `+` new, `~` edited, `✗` delete, `!` failed), then a `─ in jira ─`
    divider and the worklogs Jira already has, dimmed with `✓`.
  - Rows in Jira are editable too: the cursor moves into them, `s`/`d`/`n`/`e`
    edit → row becomes `~ edited` and moves up to pending; Backspace marks
    `✗ delete` (Backspace again undoes). Nothing touches Jira until `p`.
    A Jira worklog cannot change ticket or date (delete + re-add).
  - **Row order is stable while editing.** Rows sort by start time, but a
    row being walked with Enter stays where it is until the walk ends
    (Enter after description, Esc, or focus leaving the row). Only then does
    the list re-sort and the cursor follows the row to its new place.
    Rationale: re-sorting mid-walk moved the row under the cursor, so the
    user could not tell whether the next cell belonged to the same entry.
    - AC: rows `09:30 ticket-1` (cursor) and `09:00 ticket-2`. Set start of
      ticket-1 to `08:00`, Enter → duration cell is still on ticket-1 and
      ticket-1 is still the first row. Finish the walk → ticket-1 sorts
      above ticket-2 and the cursor is on it.
    - AC: same, but Esc after changing the start → value reverted, no
      re-sort.
    - AC: change the start, then click another row → start is saved, list
      re-sorts, cursor lands on the clicked row.
  - Inline edit on the highlighted row (cell becomes an editor, no modal):
    `s` start (type `HH:MM` or `HHMM`, or `↑/↓` step 15 min, `Shift+↑/↓`
    step 1 h) · `d` duration (type Jira grammar, or `↑/↓` step 15 min,
    `Shift+↑/↓` 1 h) · `n` description. `Enter` on a row starts at the
    start cell; `Enter` commits and moves start → duration → description,
    and a final `Enter` leaves edit mode (Tab is not a walk key). **Leaving the cell in any
    way saves it** — Enter, clicking another cell/row/pane, changing
    day, pushing. Values stay on the row (and in `state.json`) until the
    batch push. Only `Esc` reverts. Unparseable text on unfocus keeps the
    old value and shows an error in the status line.
  - The popup (R5) is for new entries only (`a` on main, Enter on a ticket).
    Existing rows are edited inline; to change ticket or date, delete + re-add.
  - Backspace or Delete removes the row.
  - Start time is **always `09:00` by default** (config `default_start_time`).
    No auto-stacking; the user sets it by hand when it matters. Overlapping
    entries are allowed and flagged with `!`.
  - Title is optional. Empty title shows `(no title)` dimmed; the worklog is
    pushed without a comment.
- `←`/`→` switch pane. `p` pushes this day only (R6).
- AC: from tickets pane, `Space` on `ABC-411` then `u` `2h` Enter, `n`
  `fix expiry` Enter produces a staged row `09:00 2h ABC-411 fix expiry`
  and the main screen shows `1 staged` on that day.

**R5. Entry form (popup)**
- Fields, `↑`/`↓` order: issue (fuzzy over tickets pane list, prefilled), date
  (`←/→`), start (default `09:00`, `↑/↓` 15 min, typeable), duration,
  description (multi-line; `Ctrl+Enter` / `Shift+Enter` on terminals with
  the Kitty keyboard protocol such as Ghostty, kitty, WezTerm, iTerm, and
  `Ctrl+J` everywhere, insert a newline; plain Enter commits).
- Duration grammar = Jira's: integer + unit, units `w d h m`, any order,
  spaces optional. Valid: `2h`, `1h30m`, `1h 30m`, `90m`, `1d`, `1d 2h`.
  Unit required (`2` rejected), no decimals (`1.5h` rejected), no bare
  trailing number (`1h30` rejected). `d` = 8h, `w` = 5d.
  **Snapped to nearest 15 min, minimum 15 min.** Displayed Jira-style:
  `1h 30m`. Invalid input turns the cell red with hint `e.g. 1h30m, 90m`
  and stays in edit.
- Shows "on this issue today: Xh · day total: Yh · remaining: Zh".
- Enter saves as a staged (`pending`) entry. **No Jira call.** Esc cancels.
- Buttons `[ Save ] [ Cancel ]` at the bottom for mouse.

**R5b. Local entry CRUD**
- Edit and remove work on staged entries from the prepare pane or the popup.
- AC: removing a staged entry updates the day total on main immediately.

**R6. Batch push**
- One key pushes all pending entries in the current week; confirm prompt shows
  count and total hours. Variant: push only the selected day.
- Each pending row → new: `POST …/worklog`, edited: `PUT …/worklog/{id}`,
  delete: `DELETE …/worklog/{id}`, all with `adjustEstimate=leave`; body =
  `timeSpentSeconds`, `started` = date + start_time in local tz, `comment`
  = ADF, one paragraph per description line (Server / DC: plain text, one
  line per description line). Confirm shows
  `push 2 new · 1 edited · 1 delete (Xh)`.
- Background thread; UI stays responsive; progress shown as `3/7`.
- On success entry → `pushed` with worklog id. On failure entry → `failed`
  with error text; push continues with remaining entries.
- AC: with 7 pending and one bad key, 6 become pushed, 1 becomes failed with
  HTTP status visible, and re-pushing sends only the failed one.

**R7. Sync from Jira**
- On start, on `r`, and whenever the user navigates outside the fetched
  window (visible week ∪ current week, plus 3 weeks back).
- Request budget, independent of how old a ticket is:
  - mine and history: one JQL search each with `fields=worklog`; Jira embeds
    the first 20 worklogs per issue. Worklogs are filtered to my account id
    (other people can log on my tickets) and to the window. An issue whose
    `total` exceeds 20 is re-fetched per issue with `startedAfter/Before`.
  - watchlist: always per issue with `startedAfter/Before` — shared tickets
    carry years of other people's entries, the window keeps it tiny.
  - Typical: 15 tickets → 2–4 requests.
- Jira is the source of truth for pushed rows: on every sync, local
  `pushed` entries take the remote start/duration/comment, and ones Jira no
  longer has are dropped. Rows with a pending edit/delete are left alone.
  Unknown remote worklogs are shown as pushed with no local entry.
- A pushed row inside the sync window on an issue none of the three lists
  covers (mine / watched / history) is checked on its own: `GET
  …/issue/{key}/worklog` filtered to me and the window (404 / 403 = none of
  mine; a network error leaves it unchecked). Its rows are then reconciled
  like any other, so a row that isn't this account's — e.g. one carried over
  from another account's state before 0.6.1 — disappears from the summary
  and the totals. Costs nothing when every pushed row is already covered.
- Sync never deletes pending entries or the watchlist.

**R8. Config and auth**
- `~/.config/jira-krub/config.toml` (mode 600):
  `base_url`, `email`, `api_token`, `hours_per_day` (8), `jql` (override),
  `default_start_time` ("09:00").
- Env `JIRA_API_TOKEN` overrides `api_token` when set. Token never logged.
- Config is created by the setup screen (R0), not by hand; hand edits still
  respected.

**R9. Mouse support**
- Enable crossterm mouse capture. Every drawn widget records its `Rect`;
  clicks are hit-tested against those.
- Main: click day row selects, double-click opens; click `◀`/`▶` shifts week;
  click week label = today; click staged count = push confirm; wheel = week.
- Day view: click selects row and focuses pane; double-click on a ticket =
  quick stage; drag ticket → right pane = quick stage; click `◀`/`▶` in
  title = prev/next day; wheel scrolls the pane.
- Prepare pane cells: **single click** on a start / duration / title cell
  enters edit for that cell (same as `s`/`u`/`n`); click inside the cell
  while editing moves the cursor; clicking anywhere else commits the edit
  (another cell then starts editing).
  While editing, `▲`/`▼` glyphs at the cell
  edges are clickable (±15 min) and the wheel over the cell steps too.
  Editable cells are drawn with a dim underline so they read as clickable.
- Popup: click focuses a field; click `←→`/`↑↓` glyphs step; click buttons.
- Footer hints are clickable and act like their key.
- Keyboard remains complete; the mouse never has an action the keyboard lacks.
- Note: with capture on, native text selection needs Shift+drag.

**R9a. Key conventions, app-wide — NAV and EDIT**

Every screen is in one of two modes. **NAV** is the default; **EDIT** means
exactly one field is open for typing.

| Key | NAV | EDIT |
|-----|-----|------|
| `↑` `↓` | move focus between rows | commit the field, then move focus |
| `←` `→` | screen-level: pane (day view), year (Settings), week (main) | move the cursor inside the text |
| `Enter` | open the focused field; toggle a checkbox / chip; activate a button | commit. On a *walk* form open the next field; otherwise back to NAV |
| `Esc` | one step back (R9b) | revert the field, back to NAV |
| letters, Space | screen hotkeys (`q` `w` `s` `d` `n` `/` `,` …) | typed into the field |
| `Tab` | switch tab (Settings) | commit, then switch tab |
| `[` `]` | step the unit: day (day view), year (Settings) | typed |

- **Walk forms** — Enter commits and opens the next field: Connect,
  log-work popup, holiday row, prepare-pane row.
- **Non-walk** — Enter commits and returns to NAV: Settings Global/Year
  text fields. The workdays chip row opens the same way: `←`/`→` pick,
  Space toggles, Enter commits, Esc reverts.
- A walk form (Connect, popup) opens with its first field already in EDIT.
- **Search box = a third kind of row, "type-to-filter"** (currently the
  day-view tickets pane; any future search box follows the same rule):
  - It is the top row of its list and part of the `↑`/`↓` walk: `↑` from
    the first list row lands on it, `↓`/Enter walk back into the list.
    `/` and click jump straight to it.
  - It has no EDIT mode: typing filters immediately, no Enter needed.
    `←`/`→`/Home/End move the cursor, Backspace/Delete edit, Esc clears
    (then Esc again leaves the box).
  - While it is focused, letters are never hotkeys.
- Look: NAV field = `[ value  ]` dim brackets, focused row label bold
  accent. EDIT field = yellow background + cursor, footer shows
  `Enter commit · Esc revert`.
- `Tab` never walks fields or cells anywhere.

**R9b. Esc = step back, everywhere**

| Where | Esc |
|-------|-----|
| Cell edit | revert, back to row |
| Search box with text | clear text |
| Search box empty and focused | focus ticket list |
| Popup | close, discard |
| Push confirm | no |
| Day view, prepare pane | focus tickets pane |
| Day view, tickets pane | main |
| Settings | main, unsaved |
| Setup (first run) | quit, nothing written |
| Main | nothing; `q` quits (`q` with staged entries asks `N staged not pushed, quit? [y/n]`) |
| Ctrl+C (anywhere) | first press warns, second within 2 s quits without confirm |

**R10. Terminal safety**
- Raw mode and alternate screen restored on normal exit, `q`, Ctrl-C, panic.
- Any blocking network call happens off the UI thread.

**R16. Connect screen (rename of R0) and Settings**

*Connect* = the R0 screen: account name, site, sign-in, user, token, test,
save. Reached on first run, on 401 during sync (both: the account in use),
or from Accounts → add / edit.

*Accounts* = the saved Jira connections, from Settings → `Jira accounts…`
or `A` on the main screen. One row per account, sorted by name: `●` marks
the one in use, then name, `site · who`, `Cloud` / `Server / DC`.
The cursor moves over the buttons too: `↓` past the last row lands on
`[ Use ]`, `←`/`→` walk the buttons (and `→` from the list jumps to them),
`↑` returns to the list, `Enter` presses the focused button — on the
selected row — or, on the list, switches. Hotkeys work everywhere.
`Enter` / double-click / `[ Use ]` switches (no retyping: each account keeps
its own token), saving the config, reconnecting, and swapping to that
account's own ledger (R3) before syncing; refused during a push. `a` /
`[ + Add ]` opens Connect for a new account, used once saved. `e` / `[ Edit ]`
opens Connect prefilled for the selected account, saved without switching
to it. `d` / `[ Delete ]` asks `[y/n]`, then forgets a saved account (its
local state stays in `state.json`); the account in use can't be deleted.
`Esc` returns to where Accounts was opened from; Connect opened from
Accounts returns there.

- Account name: unique, case-insensitive (`"X" is taken`). Empty = keep
  the current name (edit / account in use) or one from the site's first
  meaningful host label, made unique with `-2`, `-3`, …
- Config: `[connection]` is the account in use (with `name`),
  `[accounts.<name>]` every other one (same keys). A config without `name`
  gets one from its site. A saved account without a token is skipped.
  `JIRA_API_TOKEN` overrides only the account in use.
- With more than one account saved, the main screen's top-right reads
  `<display name> · <account>` and the footer adds `A accounts`.

*Settings* = new screen, `,` from main. Two tabs; **`Tab`** (or click)
switches Global ↔ Year. `↑`/`↓` walk fields down to `[ Save ] [ Cancel ]`;
Enter toggles a checkbox / opens a list row / activates a button. On the
Year tab `←`/`→` (or `[` `]`) change the year; inside a text cell the
arrows move the cursor instead. `Save` writes `config.toml`,
`Esc`/`Cancel` discards.

**Global tab** — applies to every year.

| Field | Default | Used by |
|-------|---------|---------|
| Target hours / day | 8 | day status, `need`, weekly target |
| Workdays | Mon–Fri | which days count as `empty`/target; others show blank |
| Default start time | 09:00 | new entries |
| Quick-stage duration | 1h | `Space` / double-click / drag |
| History lookback (weeks) | 3 | sync window |
| Auto-watch staged-from-search | on | staging a Jira search result adds it to the watchlist |
| `Jira accounts…` | — | opens Accounts (shows `name · site · who (+N saved)`) |

**Year tab** — `◀ ▶` pick the year (defaults to the visible week's year;
years with no config show defaults).

| Field | Default | Effect |
|-------|---------|--------|
| Target hours / day (override) | blank = global | wins over global for that year |
| Days off | none | list of `date · name`; add / edit / remove. Enter walks date → name; dates accept `2026-12-5`, `12-5`, `12/05`, `1205` and are normalised to `YYYY-MM-DD` in the tab's year |

Holiday semantics: a holiday (or non-workday) shows `off` dimmed instead
of red `empty`, never needs hours, and drops out of the weekly target
(`/ 32h` in a week with one holiday). Logging on a holiday is still allowed
and counts.

Storage — `config.toml` gains sections; old flat keys still load:
```toml
[connection]           # base_url, deployment ("cloud" | "server"; absent =
                       # from host), email (Cloud) | username (Server, absent
                       # = PAT), api_token
[global]               # hours_per_day, workdays, default_start_time,
                       # quick_stage, lookback_weeks, auto_watch
[year.2026]            # hours_per_day (optional)
holidays = [{ date = "2026-01-01", name = "New Year" }]
```

AC:
- Given a holiday on Wed, when the week is shown, then Wed reads `off`
  (dim), the week target is 32h, and Thu is still `empty` red.
- Given year 2026 override = 7h, when a day has 7h pushed, then it is ✓;
  in 2025 the same day needs 8h.
- Given workdays exclude Fri, then Fri shows blank like a weekend.
- Given Settings changed and saved, then main re-renders immediately with
  the new targets without a re-sync; lookback changes trigger a re-sync.
- Given `Jira accounts…` then Accounts opens; `Esc` returns to Settings,
  not main (also from a Connect form opened there, via Accounts).

Esc table addition: Settings → main (unsaved changes discarded, no prompt
unless a field was edited — then `discard changes? [y/n]`).


**R17. Main screen tabs — My Tasks | Worklogs** (0.3.0)

*Tab bar component*
- One reusable widget, extracted from Settings (R16) and used by both
  Settings and the main screen: labels in a row, active label bold, others
  dim, each label clickable, hint `Tab switches` right-aligned. `Tab`
  cycles to the next tab and wraps. Tab never does anything else (R9a).
- On the main screen the tab bar is the **top row** of the terminal, above
  everything. The signed-in name stays right-aligned on that row. Tab body
  starts on row 1.
- Startup tab is **My Tasks**. `Esc` does nothing on either tab: both are
  tab contents, there is no "previous" to go back to (R9b: Esc never quits
  from main).

*Worklog tab*
- Today's main screen (R1) unchanged apart from moving down one row.
  Footer hint gains `Tab tasks`.

*My tasks tab*
- Lists the synced "work for me" issues (R2 default JQL, same request, no
  extra fetch), **grouped by Jira status name**. Groups ordered by status
  category: `indeterminate` (In Progress, In Review, …) first, then `new`
  (To Do, Backlog, …); inside a category alphabetical by status name.
  `done` never appears (already excluded by the JQL). Watchlist issues are
  **not** listed here.
- Group header row: `─ <status> · <count> ───`. Not selectable: `↑`/`↓`
  skip it. Groups are not foldable in this version.
- Issue row: `KEY  summary  [due …]  updated <rel>`; summary truncated by
  display width; `due` column blank when the issue has no due date.
  - `due today` and `overdue Nd` in warn colour; `due Fri 19 Sep` when the
    date is inside the current week; `due 30 Sep` otherwise (year added
    when not this year).
  - `updated today` / `updated 3d ago`, day granularity (relative to the
    app's `today`, deterministic), dim, right-aligned.
- Sort inside a group: `updated` descending (Jira's order from the JQL).
- Sub-task nesting (R2) applies inside each status group: a child renders
  indented under its parent (or a dim `Context` head when the parent isn't
  in that group), never across groups. `Model::selected` walks selectable
  rows only — `Context` heads are skipped, `Enter` on a child opens the
  child's own URL. An assigned card's own open sub-tasks (R2 phase 1b) land
  in the card's status group even when their own status differs; no cap.
- Box title: `my tasks · N`; `· offline` appended when the last sync
  failed on network; `syncing…` while a sync runs.
- Filter box on the first row, same rule as every search box (R9a): type to
  filter without Enter, matches key or summary case-insensitively, empty
  groups disappear, `Ctrl+U` clears, `↑` from the first issue walks into
  it, cursor is not shown on a row while the box is focused.
- Keys: `↑`/`↓` `j`/`k` move · `Enter` **open the issue in the browser**
  (`<site>/browse/KEY` via `open` on macOS, `xdg-open` on Linux; status
  line `opened KEY` or `could not open browser: …`) · `r` sync · `Tab`
  Worklog · `,` settings · `q` quit. `Space`, `w`, `a`, `p` do nothing here:
  this tab is for finding work, not logging it.
- Mouse: click a row selects it, double-click opens it, click a tab label
  switches, wheel scrolls.
- Empty: `nothing assigned to you · r sync`. First launch before sync
  completes: `syncing…`.
- Settings / Connect return to the tab they were opened from.
- Browser opening goes through an application port (`UrlOpener`) so the TUI
  is testable; the infrastructure adapter spawns `open` / `xdg-open`
  without waiting for it.
- Data: `Issue` gains `status_category: StatusCategory {New, Indeterminate,
  Done}`, `due: Option<NaiveDate>`, `updated: NaiveDate` (date part of
  Jira's `updated`). The
  search request adds `statusCategory` (via `status`), `duedate`, `updated`
  to `fields`; the fake Jira and gateway tests cover them.

AC:
- Given 3 issues In Progress, 1 In Review, 4 To Do, when My tasks is shown,
  then groups appear in that order with counts `3`, `1`, `4` and the cursor
  is on the first In Progress row.
- Given an issue due yesterday, then its due column reads `overdue 1d` in
  warn colour; due today → `due today` warn; due next Monday → `due Mon 22
  Sep`; no due date → blank and the `updated` column is still aligned.
- Given the filter reads `auth`, then only rows whose key or summary
  contains `auth` remain and groups without matches are hidden; `Ctrl+U`
  restores all.
- Given the cursor on `KAN-12` and Enter, then the OS browser opener is
  invoked with `https://<site>/browse/KAN-12` and the status line reads
  `opened KAN-12`.
- Given `Tab` pressed on Worklog, then My tasks is shown; `Tab` again
  returns to Worklog; `Esc` on either tab changes nothing.
- Given the app restarted, then My tasks is the active tab.
- Given a Thai summary, then the `due`/`updated` columns stay aligned
  (display-width truncation, R9c).

**R7b. Staged, concurrent sync** (0.3.0, done)
- The assigned-to-me list is reported to the UI right after its search,
  before any watchlist or history request; My Tasks renders from it while
  the rest of the sync continues (title `· syncing…`). Ledger reconcile and
  the state save still wait for the complete result.
- Watchlist per-issue fetches, the history search and per-issue worklog
  refetches run concurrently, at most 4 requests in flight. Request count
  and ordering of results are unchanged.
- Measured on the owner's site: assigned list visible +0.9 s after the first
  frame (was +3.1 s), full sync +1.6 s (was +3.1 s).

**R9c. Display-width correctness** (0.2.2, done)
- Every cursor position, horizontal scroll, truncation and padding is
  measured in terminal columns (Unicode width), never in chars: Thai
  combining marks are 0 columns, CJK 2. `←`/`→` move by grapheme cluster;
  `⌫` deletes one code point (macOS behaviour). Mouse clicks map a column to
  the grapheme start under it.

### P1 — Should have (fast follow)

**R11. Git hints for backfill**
- Config `repos = ["~/code/foo", ...]`. For the selected day, run
  `git log --since --until --author=<email>` in each repo, extract keys
  (`[A-Z][A-Z0-9]+-\d+`) from branch/commit messages, show a "suggested"
  section in the issue picker with commit subjects as title hints.

**R12. Repeat and templates**
- `y` = copy last workday's entries to the selected day as pending.
- Config `templates = [{ issue = "OPS-1", minutes = 15, title = "standup" }]`
  with a key to apply all templates to a day.

**R13. Remote edit/delete of worklogs** — *moved to P0, done (see R4/R6)*
- Local states `modified` / `deleted` carry the Jira worklog id; a failed
  update/delete keeps its intent and is retried on the next push.

**R14. Fill-to-target helper**
- In the entry form, a key sets duration to what is left to reach 8h that day
  (snapped down to 15 min).

**R15. Auto-stack start times (off by default, user explicitly does not want it on)**
- Config flag only. When on, a new entry defaults to the end of the previous
  staged entry instead of 09:00.

### P2 — Future (design for, do not build)

- **Calendar hints**: ICS feed URL → meetings offered as entries against a
  watched "meetings" ticket.
- **Tempo backend** behind a `WorklogBackend` trait.
- **Keychain token storage** via macOS `security` CLI.
- **Watchlist auto-expiry**: drop watched issues once they reach Done and
  have no entries in the last N weeks.

## 6b. UI Reference

Three screens. All mockups at 80 columns.

**Setup — first run**
```
┌ jira-krub · setup ───────────────────────────────────────────────┐
│                                                                  │
│   Jira site   [https://jira.company.com▏                  ]      │
│               e.g. https://company.atlassian.net                 │
│   Email       [you@company.com                            ]      │
│   API token   [••••••••••••••••••••••••••••••••••••••••••]       │
│               id.atlassian.com/manage-profile/security/api-tokens│
│                                                                  │
│   ✓ signed in as Nawanop K.                                      │
│                                                                  │
│               [ Test connection ]   [ Save & start ]   [ Quit ]  │
└──────────────────────────────────────────────────────────────────┘
 ↑↓ field · Enter test/save · Esc quit
```

**Main — Worklog tab (week summary)**
```
  My Tasks   Worklogs                                         Tab switches

 jira-krub   ◀ 07 Sep   [ 14 Sep → 20 Sep ]   21 Sep ▶     32h / 40h
┌──────────────────────────────────────────────────────────────────────────────┐
│   Mon 14   ████████████████████████  8h        ✓                              │
│   Tue 15   ████████████████████████  8h        ✓                              │
│ ▶ Wed 16   ██████████████████░░░░░░  6h15      need 1h45      2 staged        │
│   Thu 17   ░░░░░░░░░░░░░░░░░░░░░░░░  0         empty                          │
│   Fri 18   ────────────────────────  –         future                         │
│   Sat 19                                                                      │
│   Sun 20                                                                      │
└──────────────────────────────────────────────────────────────────────────────┘
 [a add] [Enter open day] [p push week] [← →] week  [t today] [Tab tasks] [q quit]
```

**Main — My tasks tab**
```
  My Tasks   Worklogs                                         Tab switches

┌ my tasks · 8 · synced 2m ago ────────────────────────────────────────────────┐
│ 🔍  type to filter                                                           │
│ ─ In Progress (assigned to me: 3) ──────────────────────────────────────────│
│▶  KAN-12    Fix auth token expiry               due Fri 19 Sep  updated today│
│   KAN-9     Refactor worklog sync               due today       updated 1d ago│
│   STW-140   Support: SSO outage                                 updated 3d   │
│ ─ In Review (assigned to me: 1) ────────────────────────────────────────────│
│   KAN-11    Add retry to client                 overdue 2d      updated 5h   │
│ ─ To Do (assigned to me: 4) ────────────────────────────────────────────────│
│   KAN-14    Migrate config                      due 30 Sep      updated 2d   │
│   KAN-15    Fix pagination                                      updated 6d   │
│   KAN-16    Write docs                                          updated 8d   │
│   KAN-17    Cleanup                                             updated 12d  │
└──────────────────────────────────────────────────────────────────────────────┘
 Enter open in Jira · ↑↓ move · / filter · r sync · Tab worklogs · , settings · q quit
```

**Day view — tickets | prepare logwork**
```
┌ ◀ Wed 16 Sep ▶ · staged 6h · pushed 15m · need 1h45 ─────────────────────────┐
│ tickets                          │ prepare logwork                           │
│ 🔍 supp▏                         │   start  dur   ticket    title            │
│ ─ mine + watchlist ─────────────│ ▶ 09:00  2h    ABC-411   fix expiry check │
│ ▶ * STW-123  Support rotation    │   09:00  4h    ABC-398   merge sync       │
│ ─ jira (2) ─────────────────────│   09:00  15m   OPS-7     (no title)       │
│     STW-140  Support: SSO outage │ ─ pushed ──────────────────────────────── │
│     STW-138  Support tooling     │   09:00  15m   OPS-7     standup       ✓  │
│                                  │                                           │
│ [Space stage] [Enter popup] [w]  │ [s start] [d dur] [n title] [e] [⌫]       │
└──────────────────────────────────────────────────────────────────────────────┘
 [p push day]  [← →] pane  [ [ ] ] day  [Esc main]
```

**Popup — entry form**
```
        ┌ log work ─────────────────────────────────────┐
        │  Issue     ABC-411  Fix auth token expiry      │
        │  Date      Wed 16 Sep        ← →               │
        │  Start     09:00             ↑ ↓ 15m           │
        │  Duration  1h30m▏                              │
        │  Title                                         │
        │  Detail                                        │
        │                                                │
        │  on issue today 2h · day 6h15 · need 1h45      │
        │                    [ Save ]  [ Cancel ]        │
        └────────────────────────────────────────────────┘
```

**Daily flow:** open → Enter on today → `Space` on 2–3 tickets → `u`/`n` fill
each → `p` → `y`. Friday: `[` back a week, red days jump out, fill them.

## 7. Decisions

Resolved from Q&A on 2026-09-15.

| Topic | Decision |
|-------|----------|
| Default issue list | My un-done assigned issues ("work for me") |
| Other tickets | Local **watchlist**: add by key, remove by key. No Jira writes to issues |
| Issue create/edit/delete | Out of scope. Tool is read-only on issues |
| Start time | Always defaults to 09:00; per-entry editable inline or in popup. No auto-stacking |
| Main screen | Days only, one row per day with hours + status. No ticket grid |
| Day view | Two panes: tickets (search + watchlist + mine) → prepare logwork (staged entries) |
| Staging | `→`/Space quick-stage with 1h/09:00/no title; Enter for popup; edit inline on right |
| Search | Local filter instantly; Jira search after 300 ms debounce, ≥ 2 chars, cached |
| Mouse | Full click/drag/wheel support, keyboard-equivalent; single-click edits a cell |
| Esc | Always one step back; never quits from main |
| Duration input | Jira grammar, integers + unit only (`1h30m`, `90m`), no decimals, no bare numbers. Snap to 15 min, min 15 min |
| Inline editing | Start/duration/description edited in-cell on the prepare pane; popup only for new entries |
| Re-sort timing | Prepare rows re-sort by start time only when the Enter walk ends or focus leaves the row, never between cells |
| Remaining estimate | Unused; always `adjustEstimate=leave`, field never shown |
| Holidays / workdays | Per-year holiday list and global workdays in Settings (R16); shown as `off`, excluded from targets |
| Storage | Single JSON state file; SQLite not needed at this scale |
| Main tabs (0.3.0) | Top row tab bar `My Tasks | Worklogs`, one reusable component shared with Settings; `Tab` cycles; My tasks on every launch; Esc inert on both |
| My tasks | Same JQL result as R2, grouped by status name, category order in-progress → to-do; Enter opens the issue in the browser; no logging actions, no watchlist rows, no Done |
| Global staged warning | Removed; per-day `+Xh staged` and the day view are enough |
| First run | In-app setup screen (site URL any https host, email, masked token, test before save) instead of example-config-and-exit |

## 8. Open Questions

- **Q6 (eng)** — `/rest/api/3/search/jql` availability on the company site.
  If 404, fall back to `/rest/api/3/search`. Verify on first real run.
- **Q7 (user, non-blocking)** — Watchlist rows for issues that reach Done:
  keep showing until removed by hand (assumed), or auto-hide?

## 9. Phasing

| Phase | Scope | Exit criterion |
|-------|-------|----------------|
| 0 (done) | Scaffold | — |
| 1 (done) | R0 setup screen + R1 main screen + R3 state file + R2 watchlist + R4 day view (local filter only) + R5 popup + R5b CRUD | A week can be staged fully offline, watchlist survives restart |
| 2 (done) | R6 batch push + R7 sync merge + R8 config + R10 + R4 Jira search | Real week logged end-to-end, zero web UI |
| 3 (done) | R9 mouse | Everything reachable by click |
| 4 | R11 git hints + R12 repeat/templates + R14 fill | Forgotten day backfilled in < 2 min |
| 5 (done) | R13 remote worklog edit/delete | — |
| 6 | R17 main tabs + My tasks (0.3.0) | Undone work visible by status; one keypress to the issue in Jira |
| 7 | R15, then P2 as needed | — |

No hard deadline. Phase 2 is the first version worth using daily.

## 10. Implementation status (2026-09-17)

| Req | Status | Notes |
|-----|--------|-------|
| R0 connect | done | renamed from setup; `↑↓` walk, no Tab; returns to Settings when opened from there |
| R16 settings | done | Global / Year tabs (`Tab` switches), workdays, holidays, per-year target; `off` days excluded from targets; config.toml sections with legacy load |
| R9a key conventions | done | Tab never walks fields; `↑↓`/Enter walk; `[` `]` step day/year |
| R1 main | done | bar shows pushed █ / staged ▓; `N staged` clickable |
| R2 issue list | done | watchlist first, mine, then "logged recently"; Jira search results auto-watch when staged |
| R3 state | done | `state.json`, DTO-mapped, atomic write |
| R4 day view | done | `[` `]` only = prev/next day, `←`/`→` = pane; `Space`/double-click/drag stage; `d` = duration, ⌫/Del = remove |
| R5 popup | done | fuzzy suggestions over local issues; Enter on Issue accepts |
| R5b CRUD | done | inline cells, first keystroke replaces |
| R6 push | done | title optional (no comment sent); per-entry failed state with HTTP message inline |
| R7 sync | done | history JQL looks back 3 weeks |
| R8 config | done | |
| R9 mouse | done | click / double / drag / wheel / footer buttons; `▲▼` steppers while editing |
| R9b Esc | done | |
| R10 safety | done | panic hook restores terminal, mouse capture and bracketed paste |
| R13 remote edit/delete | done | adopt Jira-only rows on first edit; `~`/`✗` markers; PUT/DELETE in the same batch |
| R9c display width | done | 0.2.2: Thai/CJK cursor, scroll, truncation, padding by column; `←→` by grapheme |
| R17 main tabs + My tasks | done | 0.3.0: tab bar widget shared with Settings, starts on My Tasks, Enter opens the browser through a `UrlOpener` port |
| R7b staged concurrent sync | done | 0.3.0 |
| R11, R12, R14, R15 | not started | P1 |

Verified end to end against a local fake Jira (setup → sync → search → watch →
stage → inline edit → push with one failure → restart with state intact).
Verified against the owner's real Atlassian site since 0.1.0.
