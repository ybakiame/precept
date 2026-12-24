# Precept Operator design system

![Precept](design/brand.svg)

This is the visual and interaction system of the Precept Operator desktop app. It turns the [NSH Design Guides](https://nsh.dev/docs/design-guides.md)
into this app's decisions: its tokens, its controls, its motion and its words.
Product behavior and authority rules live in the [UI standards](../../docs/product-ui.md);
where this file and that contract seem to disagree, the contract wins and the
disagreement is a bug to fix here.

Every screen is built from the app's `ui` layer (`src/ui/`). Colors come from
semantic tokens, geometry from `ui::scale`, motion from `ui::motion`, icons from
`ui::icons`. Palette values live in `vendor/nsh-ui/crates/palette`. Brand artwork lives under `design/`.

The app consumes an Apache-2.0 NSH UI snapshot in `vendor/nsh-ui`. Its
[revision](../../vendor/nsh-ui/REVISION) identifies the upstream commit.
Update the snapshot as a unit and keep the NSH core and base overrides in
`apps/Cargo.toml` on the same revision as the Desktop. The shared crates
provide semantic palettes, visual styles, contrast checks, OKLCH editing,
motion timing, sliders and segmented controls. The app supplies localized
labels, preference storage, frame ownership and save behavior.

## 1. Promise and personality

> **Open it, see where things stand, make the one decision that is waiting.**

Precept is a place developers return to for a minute at a time: to check the daemon is
up, to confirm a suggestion an agent made, to hand a task to the next session. The
interface earns that return visit by being *fast to read* and *pleasant to touch*.

| Quality | What it means on screen | What it rules out |
| --- | --- | --- |
| **Calm** | Graphite surfaces, one accent, hairlines instead of boxes, generous but regular spacing | Heavy outlines on every control, colored panels, alert banners for ordinary facts |
| **Certain** | Every state in words, the next action named, exact records before decisions | Spinners without labels, success claims Precept did not observe, color-only status |
| **Alive** | A live dot that pings while the daemon answers, segment selections that slide, dialogs that rise, a check that grows in when a step completes | Ambient decoration, motion on data that ticks, entrance animations on every refresh |

Six working principles:

1. **The waiting decision is the focal point.** Each page has one primary object
   and at most one primary button. Work waiting (suggestions to review) has its own
   destination in the sidebar, and a count beside it once the daemon reports an
   exact total.
2. **Surfaces step, lines whisper.** Hierarchy comes from five surface steps and
   hairlines. Strong boundaries are kept for things you type into.
3. **Say the state, then show it.** Status is a word first; color, icon and motion
   reinforce it. The same word is used in the sidebar, header, toast and docs.
4. **Overlays float; pages never jump.** Toasts, menus, popovers, dialogs and
   sheets render in the overlay layer. Nothing that appears for a moment may push
   page content.
5. **Motion explains a change, once.** Every moving thing has a reason in the
   [motion inventory](#9-motion), uses a token, and stops under reduced motion.
6. **Finish every state.** Empty, loading, refused, unreachable and stale are
   designed screens with a next step, not blank space.

## 2. Who, where, and the primary tasks

The primary setup is a Windows Desktop window operating an Precept daemon that runs as
a systemd user service inside WSL2. There is no terminal or web interface; the
`precept` CLI covers headless use. Mobile is not a target.

Tasks, by how often they happen:

| Rank | Task | Where | Must be one step from |
| --- | --- | --- | --- |
| 1 | See whether the daemon answers and what it last read | Sidebar status row, page header | Every page |
| 2 | Review a suggestion and confirm or reject the exact record | To review | The sidebar, Overview, toast |
| 3 | See why a rule reaches agents or not; add a preference | Rules and Global rules | The sidebar, Overview |
| 4 | Resume an agent's work session | Activity → Sessions | Sidebar, Overview |
| 5 | Share a project with an agent | Access control | Sidebar, Overview |
| 6 | First-time setup: connection, Profile, one project, optional agent access | Independent launch guide; Runtime remains the reusable setup surface | First launch, Overview attention list, Runtime |

### First-launch guide

While not finished and not permanently dismissed with **Don't show again**, the
focused launch guide opens automatically once the first live project list loads
and the connected Profile has no projects (never flashing open beforehand). It
has one job: get the operator to a usable project without making them learn the
navigation first.

| Step | Required | Primary result | Reused workflow |
| --- | --- | --- | --- |
| 1 · Connection | Yes | A live daemon answers | Connection checks, Start and Connect |
| 2 · Profile | Yes | The daemon serves its Profile | The Profile file, or why it is unavailable |
| 3 · Project | Yes | One existing Git checkout is registered | Folder check and Add |
| 4 · Agent access | No | The selected project is shared, or the operator continues without sharing | Existing per-project agent switch |
| Done | — | A clear completion state before Overview | Open Overview |

- A 248-point rail names the four steps and each one's observed state in a word
  (Done, In progress, Next, After the step above, Optional) and how many of the
  three required steps are done; the page explains the step once, in a sentence.
  One selection fill slides to the current step; completed steps show a check.
  A future step is disabled until the required steps before it are complete.
- The page keeps the app's own title bar and window buttons. **Skip setup**
  (and Escape) closes the guide for this session without stopping automatic
  opening on future empty launches; **Don't show again** and finishing the
  guide persist dismissal in `settings.toml` so it stops opening on its own.
  Neither creates a Profile, grants writes or changes a repository.
- The footer keeps **Back** and one primary continuation together. Continuation
  is disabled until the current required step is observed complete. The Agent
  step says it is optional and may be finished without sharing.
- **Reopen launch guide…** in Runtime starts at the first incomplete step.
  The attention list on Overview uses the same observed order, so skipping never
  leaves the user without a route back.
- Connection, Profile and project actions keep their existing labels, guards,
  previews and error copy. The guide adds context, not a second write path.

## 3. The shell

![Window shell blueprint](design/shell.svg)

| Region | Size | Surface | Contents |
| --- | --- | --- | --- |
| Title bar | 36 high | Chrome, based on `panel` | Drag region, window caption buttons; the close button washes `danger` on hover |
| Sidebar | 220 wide, the window's full height (a wrapped row below 900) | `sidebar`, trailing hairline | Brand mark and name; one persistent Workspace switcher (28 rounded avatar tile, name, `branch · clean/changes` caption, chevron) above Overview, To review (waiting count), Project rules, Activity, Memory and Access control. Global contains Global rules, Project management, Agents and Personal sync. System contains Runtime and Diagnostics. Settings sits in the foot with a top hairline above the one-line status row (dot + target name), Command Palette and Keyboard Shortcuts |
| Page | the rest, inset 24 (8 when compact); content at most 960, wide multi-column layouts at most 1080 | `background` | Header, page toolbar, one scroll region (active page mounted only) |
| Overlay layer | the window | — | Toasts (bottom-right, 16 from the edges), menus, popovers, dialogs, sheets |

**Sidebar rows.** 32 high, icon 16 in a fixed lane, label, and a trailing lane
for state: on **Runtime**, a success check once both steps
(Connection and Profile) are ready or a tabular
`n/2` count while incomplete; on **To review**, a `primary` count
pill showing the daemon's exact count of suggested records (`profile.review.count`,
personal scope plus the selected project), read again when the target, project or
a decision changes. Unknown or refused hides the pill; zero hides it too, and
nothing ever shows "0" for "not counted". Its spoken name carries the count
("To review, 3 waiting"). An `inset` indicator slides between destinations in the scrolling list.
Pinned Settings uses its own indicator, with the active row's icon in `primary`
and label in medium weight; hover is a lighter wash. Pointer clicks leave no
focus outline; keyboard focus shows the visible focus ring (`focus-visible`). Midnight adds a 3 px leading rail. Minimal adds a short underline. Global and System use static, non-collapsible
`CAPTION` headers in semibold `muted` text. The list scrolls between the pinned switcher and footer.
Agents shows a warning dot for outdated or broken entries.

The UI layer adapts `nsh-ui-components` palettes, navigation, status, switches,
list surfaces, settings, chips, callouts and metrics. Workspace Rules shows
Effective with scope and state filters, Conventions and Built-in overrides.
Neutral callouts name the project. Global rules shows Personal preferences and
Built-in defaults with Profile-wide notices. **To review** explains the selected scope.
Access control owns project permissions and repository files. The launch guide
reuses the permission rows. **Allow suggestions & work sessions** aligns with
the other switches and shows inline help without a separate info popover. Only Personal preferences offers personal rule trust.
Agents owns the integration matrix. Settings separates Appearance, Application
(shortcuts and updates) and Daemon (work-session limits and read-only trust links).
Overview groups runtime setup and workspace decisions with one primary action.

**Resize grip.** A small grip in the window's bottom-right corner, drawn over the
page; it takes no row, so the sidebar reaches the bottom edge.

**Status row.** Pinned to the sidebar foot under a hairline, beside the Command
Palette search button (`Ctrl+K`) and the keyboard shortcuts button (`Ctrl+/`):
one line with an 8 pt dot and the target name alone (for example `archlinux`),
truncated if narrow so it never wraps. It is a ghost button that opens **Runtime
checks → Connection**. Its tooltip and accessible name carry the full state,
target, last read result and successful-read time; keyboard focus shows the
same tooltip, and the page header does not repeat them.

![Status dot states](design/live-pulse.svg)

| State | Dot | Word | Motion |
| --- | --- | --- | --- |
| Ready, live | filled `success` | Connected / 已连接 | A ring pings out every 2.4 s |
| Reading | filled `warning` | Reading… / 读取中… | Breathes (pulse) |
| Offline preview | filled `muted` | Preview / 预览 | none |
| Unavailable | hollow `error` | Unreachable / 无法连接 | none |
| Refused | hollow `error` | Access refused / 访问被拒 | none |
| Task error | hollow `warning` | Needs attention / 需要处理 | none |

**Page header (title bar).** 15 pt semibold (`HEADER`, a header role) beside
the sidebar toggle, plus an information button when the page has a longer
explanation. The active project lives in the sidebar switcher rather than a
header scope badge; target and read details live only in the sidebar status
tooltip and spoken name. The right side of the top bar holds **only** the
small ghost `Reconnect` button and window caption controls—no user avatar, no
`Copy visible page` button (still bound to `Ctrl+Shift+C`), and no header
version pill (version belongs in `Settings → Application → Software updates` and
`Diagnostics`). A page's own primary command (Add preference…) lives in its
toolbar, not in the header.

**Compact (< 900 wide).** The sidebar becomes a wrapped destination row above the
page, group labels and the brand hide, the status row stays, and dialogs keep a
16 pt margin from the window edges.

## 4. Color

![Graphite roles](design/palette.svg)

Visual style sets corner radii independently of color. Pills stay round.
Type, spacing and hit targets stay fixed. See the [radius scale](#6-space-radius-elevation).

Every theme has
light, dark and high-contrast forms. Colors follow the selected style by default. Default style uses Graphite. Manual palette choices persist across style changes. Language defaults to the system setting with English fallback. The style, the chosen theme, the
custom theme's seeds, color mode, contrast, window material, text size and language are saved on this computer in `settings.toml`
(owner-only, beside the saved connection), with the shortcut overrides; `--theme`,
`--appearance` and `--locale` at launch win for that launch.

| Theme | Character |
| --- | --- |
| Graphite | Neutral near-black (or paper-white) with an iris accent. The quietest; the default |
| Harbor | Deep navy with a periwinkle accent |
| Ledger | Warm paper and walnut with a terracotta accent |
| Instrument | Green-black with a mint accent |
| Lanpath | Indigo accents and softly tinted surfaces |
| Ocean | Clear blue accents and cool surfaces |
| Teal | Deep teal accents and green-tinted surfaces |
| Custom | The operator's own, derived from the seed colors below |

### Custom theme

The operator picks **primary**, **background** and **text**. The **supporting color** follows primary until edited and can be linked again. A seed gives its role a hue and character, not an exact value; every
role is derived in OKLCH (`operator/custom.rs`) for light and dark:

- The floor keeps the background seed's hue and at most 0.03 of its chroma, at a
  lightness fit for the mode (0.93–0.985 light, 0.13–0.26 dark; a seed of the
  wrong lightness for the mode gives a fixed one). The supporting hue tints `inset`.
  The other surfaces step from the floor.
- Text, muted, border, accent and the status colors keep their hue (status hues
  are fixed, never taken from a seed) and move along the lightness axis until they
  reach their ratio over every surface: text 7:1, muted 4.6:1, accent and status
  4.5:1, border 3:1. `on_primary` and `on_danger` are a near-white or a deep ink
  of the fill's hue, whichever reads better, and white or black when neither
  reaches 4.5:1. A color outside sRGB keeps its lightness and hue and loses chroma.
- So any seeds pass the same contrast test as the presets; the test also runs
  over extreme and pseudo-random seeds. High contrast replaces the custom theme as
  it replaces every theme.

Four tiles show the seed name, its `oklch()` value, and a swatch and hex value for
the color it becomes in the current mode. Each tile opens an anchored color picker
with a color area, labeled OKLCH sliders, a CSS color field, and swatches from the
preset themes for that seed. Escape closes the popover and restores focus to the
tile. Dragging previews the whole window. Releasing the drag, committing a field
value, stepping a slider with the keyboard, or picking a swatch saves the finished
change and selects the custom theme. **Start from** copies a preset's accent,
floor and text in the current mode as seeds. **Reset colors** returns to Graphite's.
The card ends with the lowest contrast text, secondary text and accent reach on
the opaque theme surfaces. The seeds are kept in `settings.toml`
(`[appearance.custom]`) whichever theme is chosen.

### Window material

**Solid** (the default), **Mica**, **Mica Alt** or **Acrylic**, with a background
opacity from 45 to 100% (82% by default). Windows launches the main window
composed for a system backdrop, with native rounded corners and shadow. Switching
between Solid and any material takes effect immediately. On Windows 11 the
system draws DWM Mica, Mica Alt (tabbed), or Acrylic (transient).

Over a material, the floor uses the chosen opacity. The sidebar adds 6 percentage
points, the title bar adds 8, and cards, lists and other panels add 12. Each of
those three lifted fills is capped at 96%. All four layers follow the slider
while it is dragged. Floating layers, inputs and control fills stay opaque.
Text contrast on translucent surfaces depends on the material's own tint layer.
High contrast keeps the window solid. On Linux and macOS the window stays solid
and the control is disabled with a reason. The saved choice is kept.

### Roles

| Role | Use | Never |
| --- | --- | --- |
| `background` | The page floor | Cards or controls |
| `sidebar` | Sidebar | Content surfaces |
| `panel` | Cards, lists and title bar use the material-aware fill. Inputs can use the opaque base color | Floating layers |
| `raised` | Everything that floats: dialogs, sheets, toasts, menus, popovers | Base regions |
| `inset` | Control fills, the selected row, a pressed wash's base | Large areas |
| `text` | Body and titles | — |
| `muted` | Secondary text, help, group labels, idle icons | The only cue for a state |
| `border` | Boundaries you interact with: inputs, the focused control (≥ 3:1) | Decorative separators |
| `hairline` | Card edges, dividers, the sidebar edge, default button edges | Inputs (too faint to find) |
| `primary` / `on_primary` | The one emphasized commitment, focus rings, selection accents, counts of waiting work | Decoration, links that are commands |
| `success` | Observed and confirmed: connected, step done, applied | "Agent says it passed" |
| `warning` | Needs attention soon: reading, suggested, writes off | Errors |
| `error` | Failed, refused, unreachable | Destructive commitments |
| `danger` / `on_danger` | Destructive commitments (Delete, Remove) and the window close hover | Error text |

### Data colors: tags

A tag's color is the operator's data, not a role. It is CSS text kept per tag in
`settings.toml` (`[tag_colors]`); a tag without one shows `oklch(68% 0.13 h)`, the
hue a hash of its name, and a tag a suggestion first brings keeps that generated
color. The operator changes it in the Tag colors sheet with the color picker, which
writes `oklch()`. A tag color only ever draws a dot and a light tint behind `text`
(`mix(inset, color, 0.16)`, edge `mix(hairline, color, 0.45)`), so every theme keeps
its contrast and the name carries the meaning.

Rules:

- **Accent budget.** On one screen: one primary button, the focus ring, and at most
  one counted badge group. If more things look accented, demote them.
- **Washes are derived, never new colors.** `mix(base, text, t)` for neutral washes
  (`wash::HOVER` 6%, `wash::PRESS` 12%; selected = `inset`) and
  `role.opacity(tint::REST)` (14%) for tinted fills: badges and icon discs.
- **Status is never color alone.** Each status color travels with a word and,
  where there is room, an icon of a distinct shape (check, triangle, circle-x).
- **Contrast is tested.** `appearance.rs` asserts 4.5:1 for every text role on every
  surface, 3:1 for `border`, and 4.5:1 for `on_primary` and `on_danger`.
  `hairline` is decorative and exempt; nothing meaningful is drawn with it alone.

## 5. Typography

Bundled **IBM Plex Sans** (`400` Regular, `500` Medium, `600` SemiBold WOFF2,
SIL OFL-1.1) carries interface text, paired with **JetBrains Mono** (`400`
Regular, `500` Medium WOFF2, SIL OFL-1.1) in `apps/ui/assets/fonts/` (registered
at startup via `ui::fonts::install()`) for identifiers, paths, digests, code,
keycaps and aligned numbers. Both stacks rely on system fallback fonts for CJK
glyphs (`'Microsoft YaHei UI', 'PingFang SC', 'Noto Sans CJK SC'` for sans;
`'Cascadia Mono', 'Noto Sans Mono CJK SC'` for monospace) so binary size stays
compact without installing Nerd Fonts or full CJK font bundles.

| Token | Size | Weight | Use |
| --- | --- | --- | --- |
| `CAPTION` | 12 | 400 / 600 | Help, metadata, badges, group labels |
| `SECTION` | 13 | 600 | Muted section headings above lists and fact strips |
| `BODY` | 14 | 400 / 500 | Body, control labels, rows |
| `HEADER` | 15 | 600 | Title bar page title |
| `SUBTITLE` | 16 | 600 | Dialog and sheet titles, brand name |
| `TITLE` | 20 | 600 | Page focal headings ("N things need you") and fact strip values |
| `DISPLAY` | 22 | 600 | Reserved for a hero title; not used on current screens |

The sizes are those of the default text size. **Settings → Appearance → Text size** sets the body
size (12, 13, 14, 15 or 16; default 14) and every step follows in proportion, rounded
to whole points: presentation code sets type only through
`scale::text::sized(<token>)`, a binding, so a change applies at once to every text.
Spacing, radii and control heights stay; a smaller setting may take captions below 12.

At most three sizes and two weights per screen. Secondary text uses `muted`, not a
smaller size alone. Nothing below 12 for reading at the default text size. Sentence case in English; no
`text-transform` on Chinese.

## 6. Space, radius, elevation

Spacing uses the 4-point Tailwind scale by relationship: 4 inside a control, 8
between related controls, 12 inside a group, 16 between groups and as card
padding, 24 between sections and as page and dialog padding, 32 around empty states.

| Radius token | Default | Lanpath | Midnight | Minimal | Use |
| --- | ---: | ---: | ---: | ---: | --- |
| Small | 4 | 8 | 6 | 4 | Badges, small buttons, segment fills |
| Control | 6 | 12 | 10 | 6 | Buttons, inputs, rows, tabs |
| Container | 10 | 16 | 14 | 0 | Cards, lists, popovers, menus, theme cards |
| Overlay | 12 | 16 | 14 | 0 | Dialogs and toasts |
| Pill | full | full | full | full | Status dots and icon discs |

| Level | Surface | Edge | Shadow |
| --- | --- | --- | --- |
| 0 floor | `background`, `sidebar`, title bar; translucent over a material | hairline between regions | none |
| 1 content | `panel`; translucent over a material | hairline | none |
| 2 anchored | Opaque `raised` (menu, popover) | hairline | `shadow_lg` |
| 3 modal | Opaque `raised` (dialog, sheet, toast) | hairline | `shadow_xl`, scrim 50% black under modals |

## 7. Iconography

One family: **Lucide** 24×24 outline SVG vectors (ISC licensed, stroke `1.6`,
round caps and joins, `currentColor`), inlined on demand in `src/ui/icons.rs`
and wrapped by `ui::icon::markup`. The Precept mark (`ui::icon::brand` /
`icons::BRAND`) is the exception: a P and a full stop (a stated rule, settled,
reaching the agent), drawn heavier for its small sizes. Its sources are
`design/icon/` (the app tile, its 16–24 px drawing and the bare mark);
`tools/icons/render-app-icon.sh` renders `assets/precept.ico`, which `build.rs`
embeds in `precept-desktop.exe` as icon 1 (window, taskbar, Explorer). Sizes: 14
in small controls, 16 by default and inside the 28 tinted discs of toasts and
dialog headers, 20 for the brand mark, 24 in empty states (inside a 48 tinted
disc). Icons supplement labels; an icon-only control always has an accessible
name and, when its meaning is not universal, a tooltip.

| Icon | Meaning | Used in |
| --- | --- | --- |
| `BRAND` (a P and its full stop) | Precept | One-color places (Launch guide button); the sidebar, header and setup title use `icon::brand`, the P in `primary` and the stop in `success` |
| `CONNECTION` (link) | Daemon connection | Set up 1 |
| `PROFILE` (card) | The Profile | Set up 2 |
| `WORKSPACES` (folder) | Projects | Set up 3 |
| `AGENTS` (plug) | Agents reading through MCP | Set up 4 |
| `DASHBOARD` (four tiles) | Project dashboard | Project |
| `PREFERENCES` (sliders) | Preferences | Project, Personal |
| `PERSON` | Personal scope | Personal preferences |
| `REVIEW` (inbox) | Suggestions waiting | To review |
| `DIAGNOSTICS` (pulse) | Diagnostics | Foot |
| `SETTINGS` (sliders) | Settings | Foot |
| `REFRESH` | Re-read | Reconnect |
| `COPY` | Copy text | Every copy button (it swaps to `CHECK` once copied) |
| `PLUS` | Add something | New preference action |
| `CHECK` | Done, confirmed | Step done, theme chosen, success toasts, Apply dialog |
| `ALERT` (triangle) | Consequential decision | Destructive Apply dialog |
| `ERROR` (circle-x) | Failed or refused | Error toasts |
| `INFO` (circle-i) | More explanation | Page information button, info toasts |
| `CLOSE` (x) | Dismiss | Toasts |
| `KEYBOARD` | Keyboard shortcuts | Sidebar foot, Settings, empty filter result |
| `RESET` | Back to the default | A custom shortcut, Reset all, a tag's generated color |
| `TAG` | A preference's tags | Tag colors button |
| `AGENT` (robot head) | Came from an agent's suggestion | A record's origin (with `PERSON` for the operator) |
| `TRASH` | Destructive removal | Delete preference, Remove project dialogs |
| `LOCK` / `UNLOCK` / `SEARCH` | Writes off / on, filter | Reserved for Profile writes and filters |

The rule document uses the shared icon family for block actions and selection formatting.

## 8. Components

The `ui` layer is the only place that styles `nsh/base`. A feature that needs a new
look adds a variant here first. Run the gallery (`PRECEPT_UI_GALLERY=1`) to see every
control in every variant, size and state in light and dark.

### Sizes

| Size | Height | Text | Icon | Padding x | Radius |
| --- | --- | --- | --- | --- | --- |
| Small | 24 | 12 | 14 | 8 | `SMALL` |
| Medium (default) | 32 | 14 | 16 | 12 | `CONTROL` |
| Large | 40 | 16 | 16 | 16 | `CONTROL` |

Compact layouts tighten padding, never height.

### Controls

| Component | Variants and states | Notes |
| --- | --- | --- |
| `button` | Default (`panel` fill, `hairline` edge; `inset` on hover), Primary, Danger, Ghost (`muted` text, hover wash brightening to `text`); selected, disabled, loading; `leading` and `trailing` slots | 1 pt edge, label centered in the frame. Keyboard focus (`focus-visible`): the edge takes `primary` and a 2 pt `primary` ring sits outside it; pointer clicks leave no outline. Loading keeps width and shows a spinner beside the label |
| `icon_button` | Ghost square of the control height; selected (a pressed toggle) | Accessible name required; press scale 0.95 |
| `copy_button` | Any button variant | Shows its result in place: the copy glyph swaps to a check that pops in and the label to "Copied" for 1.5 s, so no notification is sent |
| `nav_item`, `step_item`, `nav_item_counted` | Ghost full-width rows; `step_item` adds a numbered/done disc and caption detail for Runtime | Selected destination uses `inset` fill, `primary` icon and medium label; `step_item` has a selected border and completion check, `nav_item_counted` the count pill |
| `guide_step` | Current, done, disabled; shared sliding selection | One numbered launch-guide row with a short explanation; its number becomes a done check |
| `section` | Muted 13/600 heading, optional `trailing` slot (small ghost action or summary), 8 pt gap | Default section wrapper above lists and fact strips; replaces card titles |
| `list`, `list_row`, `list_group_header` | `canvas_panel` container (`CONTAINER` radius, `hairline` edge, `overflow-hidden`), hairline-divided rows (12×16 padding, or 8×16 `compact`), optional `warning_tint`, optional `trailing` slot, 12/600 muted group header on faint `inset` tint, hover wash, `inset` selection | Default container for collections; stays translucent over a window material |
| `chip` | `Filter` (pill; subtle `primary` fill and border when selected), `Add` (`panel` fill, `CONTROL` radius, optional trailing `+`) | Quiet state filters (Rules) and "Not set up" harness chips (Agents) |
| `progress_bar` | 4-point segmented bar (`success` done, `primary` doing, `inset` to-do) | Shared by Overview Work in progress and Activity → Sessions rows and sheet |
| `fact_strip`, `fact` | N equal facts in one `list_surface` separated by vertical hairlines (2-column wrap below 960); caption label, 20/600 value (optional status dot), caption detail (optional mono); clickable facts open their page | Used for "What agents receive" on Overview and summary metrics on Activity → Checks by commit |
| `attention_row` | List row with 32 tinted icon disc (`Accent`, `Warning`, `Neutral`), title + detail line, and one trailing action button (Primary on first row only, Default on the rest) | Used for Overview's "N things need you" list |
| `time_label`, `time_text` | Localized relative time (`2 min ago`, `Yesterday 14:05`, `Nov 20, 2025` / ZH-CN) with absolute UTC minute tooltip on hover and focus | Single shared relative-time presentation across Overview, To review, Memory and Activity |
| `keycaps` | — | A keystroke as caps (`Ctrl` `Shift` `L`), as NSH labels it for the platform; mono `CAPTION` on `inset` with a hairline |
| `Slide` | — | One selection indicator for rows across groups: measures the current row (again whenever a row or group moves) and slides to it; the rows draw no fill of their own (`quiet_selection`) except in the compact wrapped layout |
| `input` | Medium, Large, multiline, borderless `document_title`, `inline_mono`; invalid, disabled | `panel` fill, `border` edge, 12 inner padding; focus: `primary` (or `danger` when invalid) edge and a soft 3 pt ring. Document titles are borderless `DISPLAY` headings; inline mono fields sit flush in caption lines with a hover wash |
| `rule_document` | Editable, preview, read-only | Document chrome bar (breadcrumb and scope caption on the left, compact destination switch and close button on the right), borderless `DISPLAY` title over an inline mono key and `.precept/rules/<key>.md` path caption, compact one-line property rows (Enforcement with meaning caption, Applies-to chips plus add popover, Tags chips plus add popover with suggestions, Priority summary plus stepper popover, Source compact segments for new Profile records, Hard guards only when Enforcement is Hard), and a borderless RichEditor body that fills the remaining height (minimum 240 pt) and scrolls inside. Footer carries a one-line destination note on the left, Ghost Cancel and the primary action on the right |
| `field` | Label, control, help or error | Label 12 / 500; help directly under the control |
| `tabs`, `radio_group` | Segmented tabs (`compact` variant for dialog chrome and property rows); radio rows can use the hairline-list variant; selected; disabled as a whole | One silhouette for tabs; listed radios share row padding and dividers. Disabled tabs dim to 45 % and keep showing the selection |
| `menu`, `info` (popover), `tooltip` | Default bordered trigger or quiet ghost trigger with leading avatar tile and caption subtitle; menu choices are radio items or ordinary/destructive commands | `raised`, hairline, `CONTAINER`, `shadow_lg`; grow or fade from the trigger; tooltips also open on keyboard focus |
| `dialog`, `alert_dialog` | Sizes S 400, M 520, L 640; optional header icon | See below |
| `sheet` | Trailing, 440–520 (360 compact) | `raised`; header with optional reactive `subtitle_fn`, scrolling body, pinned footer |
| `toast` | Success, Info, Error | See below |
| `badge` | Neutral, Info, Success, Warning, Danger | Tinted fill, 12 / 600 |
| `tag`, `tag_list` | — | A tag chip: its color's dot and tint, `CAPTION` in `text`, `SMALL` radius; rows wrap |
| `tag_toggle` | Selected | A small ghost button `#name · count` led by the tag's dot, which turns into a check that pops in while selected; a filter |
| `tag_editor` | Disabled; invalid draft, at the limit | Chosen tags as removable chips inline (they pop in) beside a `+ Add` button that opens an anchored popover containing the tag input (adds on Enter or a comma), the rule and `n of 10` help line (in `danger` when invalid or at the limit), and suggestion buttons (`#name`, in use here first, then a starter set) |
| `slider` | Disabled | The base slider: a 4-high `inset` rail with a `border` edge, a `primary` range and a 16 `raised` thumb ringed in `primary` (a 2 pt ring with the keyboard focus); arrows, Page Up/Down, Home and End step it. It previews while dragging and commits once per finished change |
| `color_picker` | — | The base ColorPicker styled: a saturation and brightness area, three OKLCH channel sliders, a CSS color field and named swatches; it previews while dragging and commits once per finished change |
| `status_dot` | Live (pinging), Ok (still), Busy (breathing), Warning (still), Idle, Down, Attention | Filled or hollow + color + motion, always with its word beside it; hidden from screen readers |
| `empty` | Optional icon and action | Icon in a 48 tinted disc; title 16 / 600; one action |
| `surface`, `card` | Optional title | `panel`, hairline, `CONTAINER`, padding 16 |
| `choice_card` | Selected | One option shown by its own preview (themes: "Aa" on the theme's floor with its accent and status dots), its name, a `primary` edge and a check when chosen |
| `switch` | On, off, disabled | An on/off setting that takes effect at once (nsh/base switch): a 34 × 20 pill track that fills with `primary`, a 14 thumb that slides across it (`FAST`, ease-out). Settings with only two states use it, never a button pair |
| `quick_tile` | On, off, disabled | The gallery's quick setting: the whole card is the switch; its icon well fills with `primary`, its edge turns `primary` and the card tints while on; title and one detail line (what on means, or why it is off); tiles in a row share it, 180 minimum |

### Dialog

![Dialog anatomy](design/dialog.svg)

- Width is chosen by the decision: **S 400** to confirm (alert dialogs), **M 520**
  for a short form or an Apply decision, **L 640** for a wide form and **760** for
  a rule document (up to 740 high, clamped to the window less 48). The panel is
  `w-full` with `max-w = size`, inside a 16 pt window margin, so it also fits a
  narrow window. Document dialogs use edge-to-edge header and footer hairlines
  with a flex content region so the block editor fills the remaining height
  (minimum 240 pt) and scrolls inside while the header and footer stay visible;
  other dialogs scroll their content between the fixed header and actions.
- Content always fills the panel's content width (`w-full`). A fixed-width child
  inside a dialog is a defect: it is how fields once reached past the panel's edge.
- Anatomy: optional 28 icon disc (`PLUS`/`CHECK` in the accent tone, `TRASH`/`ALERT`
  in the danger tone), title (16 / 600, a header role), description (`muted`, only
  new information), body with 16 between labeled fields, a hairline, then actions at
  the trailing edge: `Cancel` and the result verb. Padding 24.
- Focus moves to the first field when the modal is ready; Escape cancels; focus
  returns to the trigger.

### Toast

- Rendered in an `Overlay` at the bottom-right, 16 from the edges, 360 wide (less
  on a narrow window), in a pass-through region: **a toast never takes layout space**
  and never blocks clicks outside its own frame. A headless test holds this.
- `raised`, hairline, `OVERLAY` radius, `shadow_xl`; a 20 tone icon in a 28 tinted
  disc (check, circle-i, circle-x), the message, and a close icon button.
- Success and Info last 4 s, Error 8 s; hovering expands the stack and pauses them;
  at most 3 visible, older ones peeking behind; Escape dismisses the newest; a swipe
  right or the close button dismisses one.
- A toast reports an outcome that is already true. It never carries the only copy of
  something the user must act on (an uncertain write is an inline notice).

## 9. Motion

![Control motion](design/motion.svg)

| Token | Value | For |
| --- | --- | --- |
| `INSTANT` | 120 ms | Hover wash, color change |
| `FAST` | 180 ms | Press, a control's state, scrim in |
| `BASE` | 240 ms | Selection sliding, glyph swap, popups and toasts leaving |
| `SLOW` | 360 ms | Dialogs and popups opening |
| `SETTLE` | cubic-bezier(0.22, 1, 0.36, 1) | Presses and entrances |
| Distances | 4 / 8 / 16 | Label rise / popup rise / toast slide |
| Scales | press 0.97, icon press 0.95, enter 0.97 | |

Every helper in `ui::motion` collapses to no motion under reduced motion: durations
become 0, scales rest at 1, pings and pulses stop, and every state is still readable.

### Motion inventory

Written before a screen's code; each line is checked in the running app before the
work is called done. "RM" is what reduced motion does.

**Shell (every page)**

| Change | Motion | RM |
| --- | --- | --- |
| Hover and press on a button or row | Wash and press share the control's transition: `FAST` on `SETTLE`; press scales to 0.97 (icon buttons 0.95) | Instant, no scale |
| Current destination changes | One indicator slides to the new row, `BASE`, ease-in-out (it jumps on its first placement). Only the latest layout measurement applies; an unchanged target never restarts the slide | Jumps |
| Page changes | The page content rises 8 without fading, `FAST`; the title rises 4, `FAST`. Neither waits for a read | Appears |
| Set-up step completes | Its trailing check pops in (scale 0.25 → 1, fade), `BASE` | Appears |
| Suggestions waiting change | The count pill pops in with the new number, `BASE` | Appears |
| Daemon answering | The status dot's ring pings out | Still dot |
| Reading | The status dot breathes | Still dot |
| Something copied | The copy glyph swaps to a check that pops in, the label to "Copied", for 1.5 s | Swap without scale |
| Toast arrives / leaves | Rises 16 and fades in, `BASE` on `SETTLE`; leaves fading to 0.95 | Appears / disappears |
| Toast stack expands on hover | The NSH stack's critically damped springs | Instant |
| Window narrows past 900 | None; the layout follows the resize (the indicator hides) | — |

**First-launch guide and Overview**

| Change | Motion | RM |
| --- | --- | --- |
| Guide step changes | One rail indicator slides, `BASE`, ease-in-out; the new step title and body rise 4 and fade, `FAST` | Indicator jumps; content appears |
| A required step completes | Its number becomes a check with `pop`, `BASE`; the footer continuation enables with a color transition, `INSTANT` | Check appears; color changes at once |
| A future step is locked | No motion; disabled opacity and the step's text explain why | — |
| Back / Continue / Skip / Finish | Shared button hover, press and focus feedback; no layout motion | Instant, no scale |
| Connection check starts / settles | Existing spinner and result reveal (`BASE`); the guide does not replay the page entrance | Spinner rests; result appears |
| Profile or project write runs | Existing button loading state; the step remains mounted and the input keeps its value | Spinner rests |
| Agent sharing changes | Existing switch thumb and track transition, `FAST`; the completion copy updates in place | Instant |
| Startup 0.6 upgrade running / settles | Full-window loading surface with determinate progress bar and 4-step checklist replaces workspace chrome; settles into one-time summary dialog (or failure surface preserving untouched source path) | Immediate |
| Guide completes | The completion check pops once, `BASE`; Open Overview uses the shared button feedback | Check appears |
| Overview attention list updates | Observed rows replace in place with the page rebuild; no entrance replay on routine refreshes; each row's action button uses shared button feedback (`FAST` on `SETTLE`, press scale 0.97) and navigates with the shared page transition | Instant, no scale |
| Overview fact strip hover / press | Each clickable fact uses shared feedback (`FAST` on `SETTLE`), hover/press wash and `focus-visible` ring without layout shift; narrow viewports wrap to 2 columns without animation | Instant |
| Overview Work in progress row hover / press | Interactive session rows use shared `list_row` hover/press wash (`FAST` on `SETTLE`) and `focus-visible` ring without layout shift | Instant |
| Agents "Not set up" chip pressed | Harness row joins the matrix in place and its chip leaves the footer; no entrance replay | Appears |
| Agents matrix cell switch toggled | Preview opens before a write. The switch stays disabled while saving and transitions (`FAST`) when the daemon reports the change | Instant |
| Agents `Update entries…` running | Invoking button dims, holds its width and shows a turning spinner; inline outdated row clears on completion | Spinner rests |

**Rules, Personal preferences, To review**

| Change | Motion | RM |
| --- | --- | --- |
| Rules view changes (Effective ↔ Conventions ↔ Built-in overrides) | Each view draws the segmented control in the same place, so its selection appears at once on the new view. The page uses the shared page change | Appears |
| Rules Effective state filter chip toggled (`Applies` / `Off` / `Overridden`) | Shared chip press feedback (`FAST` on `SETTLE`) and selection border/tint; table rows replace in place without entrance replay | Instant |
| Rules Tags filter popover opens / closes | Shared anchored popup fades and scales in (`SLOW`, 0.97 → 1) and fades out (`BASE`); Escape closes and restores focus to the Tags chip | Appears / disappears |
| Review scope tab or filter input changes | Scope tabs slide their native selection fill; grouped hairline rows narrow in place without entrance replay | Instant |
| Review suggestion row selected | Row takes `inset` fill (`FAST`); single trailing decision sheet presents from the trailing edge over a fading scrim with pinned Confirm / Reject footer | Appears |
| Built-in default or project override changes | The switch uses the shared `FAST` track and thumb transitions. The segmented control uses its native selection indicator. Controls are disabled during the write and refreshed counts and sources appear in place | Instant |
| Enable recommended opens or closes | Uses the shared confirmation dialog and its scrim and panel transitions | Appears |
| Resolution arrives or changes | The count row, marks and reasons appear in place with the page's rebuild; no entrance, no motion on data | — |
| Rule resolution read starts | A muted "Reading how each rule resolves…" line in place of the counts, no spinner on the page | — |
| Records list built or refreshed | Rows appear in place without an entrance; paging and profile/list updates never replay motion | — |
| List nears its end | The next batch is read and appended (no pages); the footer reads Load more, then "Everything is loaded" | — |
| Tag filter toggled | The list narrows at once; the toggle's dot turns into a check that pops in, `BASE` | Check appears |
| Tag or scope chip added or removed in the editor | A new chip pops in, `BASE`; a removed one leaves at once | Appears |
| Property add popover opens / closes (Applies to, Tags, Priority) | Shared anchored popup fades and scales in (`SLOW`, 0.97 → 1) and fades out (`BASE`); Escape closes the popover and returns focus to its trigger before closing the dialog | Appears / disappears |
| Rule document opens | Scrim fades in `FAST`; the panel grows from 0.97 and rises 8, `SLOW`, ease-out | Appears |
| Field focus | Edge to `primary` and the ring in, `INSTANT`, ease-out | Instant |
| Slash menu or selection format bar appears | Grows and fades from the RichEditor anchor, `FAST` on `SETTLE` | Appears |
| Block menu opens | Shared anchored menu presentation from the handle | Appears |
| Block moves | Moved block content settles in its new position, `FAST` on `SETTLE` | Jumps |
| Record sheet opens / closes | The NSH sheet's own presentation from the trailing edge, over a fading scrim | Appears |
| Decision prepared | The shared Apply dialog | Appears |
| Empty or loading list | The state appears in place; profile and list reads do not replay an entrance | — |
| Check rules starts | The button keeps its label; a separate loading row fades in rising 4, `BASE` | Appears |
| Rule state arrives | The result, waiting, connection or error region fades in rising 4, `BASE`, once per state change | Appears |
| Templates… opens / closes | The existing dialog scrim fades in `FAST`; the panel grows from 0.97 and rises 8, `SLOW` | Appears |
| Template choice changes | The shared Tabs selection fill slides natively; label color uses `INSTANT`; no layout motion | Instant selection |
| Rule report or template copied | The existing toast reports the copy; no data motion | Appears |

**Shortcuts panel**

| Change | Motion | RM |
| --- | --- | --- |
| Panel opens / closes | The NSH sheet's presentation from the trailing edge, over a fading scrim | Appears |
| Recording starts / ends | Change takes its selected fill and the keys lane becomes the recorder, `FAST` | Instant |
| A keystroke is taken | The new keycaps replace the recorder; the `Custom` badge appears | — |

**Tag colors sheet**

| Change | Motion | RM |
| --- | --- | --- |
| Sheet opens / closes | The NSH sheet's presentation from the trailing edge, over a fading scrim | Appears |
| Change color | The anchored picker fades and scales in with `SLOW`, then fades out with `BASE`; the trigger stays highlighted while open | Instant |
| Dragging the area or a channel slider | The row's dot follows the drag frame by frame; chips elsewhere update when the change ends (saved once) | Same, no animation |
| A preset or the field commits | Every chip of the tag cross-fades to the new color, `FAST` | Instant |

**Settings, Access control and Global rules**

| Interaction | Motion | Reduced motion |
| --- | --- | --- |
| Settings and Global rules tabs | Shared segmented selection, replace content in place | Instant |
| Permission switches and dependent rows | Shared thumb slide and track transition, immediate availability | Instant |
| Scope notices and trust summaries | Update text in place | Instant |

**Settings**

| Change | Motion | RM |
| --- | --- | --- |
| Theme card chosen | Colors switch at once; the chosen card's check pops in, `BASE` | Check appears |
| Color mode or language segment | One selection fill slides to the chosen segment (NSH tabs indicator) | Instant |
| Text size segment | The selection fill slides; every text takes the new size in the same frame (no animated resize, which would reflow the page repeatedly) | Instant |
| Custom seed dragged | The whole window recolors frame by frame from the dragged seed; nothing is saved until the drag ends | Same, no animation |
| Seed picker opens or closes | Anchored popover fades and scales in with `SLOW`, then fades out with `BASE`. The page layout stays in place | Instant |
| Window material or opacity changes | The system backdrop switches at once. All material fills follow the opacity drag frame by frame and the value saves on release | Same |
| Update check or download starts | The invoking button dims, holds its width and shows a turning spinner; the status stays beside it | Spinner rests |
| Update check or install state arrives | The inline state fades in rising 4, `BASE`, once per phase; download percentages update in place without replaying motion | Appears |
| Update actions arrive or leave | They stay in the same surface with the status; no popup, badge, layout shift or separate success toast | — |

**Memory**

| Change | Motion | RM |
| --- | --- | --- |
| State tab or search changes | Native Tabs selection indicator slides (`BASE`); the matching kind groups update in place | Instant |
| Memory actions menu opens / closes | Shared anchored menu fades and scales; choosing a command closes the menu | Instant |
| `Select…` / `Done` toggled | Row checkboxes appear or hide in place; batch toolbar mounts above the list once at least one note is checked | Instant |
| Memory note row pressed | Trailing detail sheet presents from the trailing edge over a fading scrim with pinned action footer | Appears |
| Disputed row `Keep it` / `Forget…` pressed | Shared button feedback (`FAST` on `SETTLE`); `Forget…` opens the confirmation alert dialog | Instant |

**Activity (Sessions, Checks by commit)**

| Change | Motion | RM |
| --- | --- | --- |
| Activity tab changes (`Sessions` ↔ `Checks by commit`) | Native Tabs selection indicator slides (`BASE`); page uses the shared page change | Appears |
| Show closed or Refresh | Session and event rows update in place; Refresh uses the shared busy feedback | Spinner rests |
| Session row hover / press | Shared `list_row` hover/press wash (`FAST` on `SETTLE`) and `focus-visible` ring; opens trailing detail sheet with pinned footer | Instant |
| Session sheet opens on a handed-over session | As every sheet; the "Waiting for pickup" badge, progress bar, items, decisions and levels appear with the sheet, no extra entrance | Appears |
| Checks by commit refreshes | The Refresh button dims, holds its width and shows a turning spinner | Spinner rests |
| Checks by commit data arrives or changes project | The shared fact strip and commit rows replace in place; no entrance replay per revision | — |
| Checks by commit `Show all` / `Show fewer` toggled | Unknown rows expand or collapse in place without entrance replay | Instant |
| A session becomes Stale or Same goal | Its badges, warning tint and remedy sentence appear with the list's rebuild; no motion on data | — |
| Close as abandoned opens | The shared dialog presents with its reason input and focus management; no custom entrance | Appears |
| Abandonment or MCP binding counts arrive | The session outcome, abandonment record and per-harness binding counts update in place; no motion on data | — |
| Session review counts change | Replace the report summary in place with the session row. Keep the existing row feedback and sheet motion. | Instant |
| Decision history opens or pages | The shared toggle and buttons use their standard press feedback. Results replace the list in place. Opening a source uses the session sheet transition. | Instant page change and reduced sheet motion |
| A session's decisions, continuations or ran-on commits arrive | They appear with the sheet's body under hairline-separated headings; no motion on data | — |
| A Same conversation row is pressed | The sheet stays open and switches to that session's content in place; no extra entrance | Instant |
| Relative time tooltip opens on hover or focus | Shared tooltip fades in place with the absolute UTC minute; page layout never moves | Appears |

**Diagnostics**

| Change | Motion | RM |
| --- | --- | --- |
| Check again and result | Shared busy feedback; the status sentence and check rows update in place | Spinner rests |
| Copy report | Shared toast appears | Appears |
| Long contract list expands / collapses | Shared disclosure animates its reveal | Instant |

**Runtime, Projects, Agents**

| Change | Motion | RM |
| --- | --- | --- |
| Runtime Connection ↔ Profile selection | The shared step-tab border, fill and label color transition with `INSTANT`; the selected panel stays mounted and appears without replaying the page entrance | Instant |
| Runtime status or check result arrives | The status words and hairline rows replace in place; a newly completed check reveals with `BASE`, rising 4, once | Appears |
| A disclosure opens / closes | The shared disclosure chevron turns with `FAST`; the region reveals with the shared collapsible motion and does not move other chrome | Instant |
| Check / Start / Connect / Add running | The button dims, holds its width and shows a turning spinner; the label stays | Spinner rests |
| Local daemon executable found or missing | The same result reveal; no layout-shifting decoration | Appears |
| Project row menu opens / closes | The shared menu grows from its trigger with `SLOW` and leaves with `BASE`; focus returns to the trigger | Appears / disappears |
| Project added, registered, moved or removed | The affected hairline row updates in place without an entrance; the menu command closes before the guarded write | — |
| Status tooltip opens on hover or keyboard focus | The shared tooltip fades in place; the page does not move | Appears |
| Configuration copied | As every copy button: glyph swap and "Copied" in place, no toast | Swap without scale |
| Agent activity refreshing | The Refresh button shows its turning spinner; rows stay until the reply replaces them | Spinner rests |
| Agent activity empty | The empty state appears in place without an entrance | — |
| A switch or quick tile turns on or off | The thumb slides and the track, icon well and edge cross-fade to `primary` (`FAST`); disabled while the daemon writes | Instant |
| AGENTS.md tile switched on | The confirmation dialog opens as every dialog (scale and fade from 0.96, `BASE`), previewing the exact block; switching off removes at once | Appears |
| Project Edit… chosen | The edit dialog opens as every dialog (scale and fade from 0.96, `BASE`) with the display name and folder fields | Appears |
| A moved folder's check arrives | The badge under the fields fades in rising 4, `BASE`, once per new result; Save enables only after an accepted check | Appears |
| Project saved or moved | The dialog closes as every dialog; the success toast names the display name; the row updates in place without an entrance | Disappears |

**Personal sync**

| Change | Motion | RM |
| --- | --- | --- |
| Export and import forms | Two persistent full-width sections share their leading edge and keep their fields mounted; no decorative entrance | — |
| Sync status, empty, unavailable or writes-off state arrives | The leading status sentence and any inline action replace in place without an entrance | — |
| Export, decrypt, preview or apply running | The invoking button dims, holds its width and shows a turning spinner; its label stays | Spinner rests |
| Apply dialog opens / closes | The existing dialog scrim fades in `FAST`; the panel grows from 0.97 and rises 8, `SLOW` | Appears |
| Conflict choice changes | The shared segmented selection fill slides natively, `BASE`; the preview updates without a page entrance | Instant selection |
| Preview replaces an earlier preview | The comparison region cross-fades in rising 4, `BASE`; the file and passphrase fields keep their contents | Appears |
| Apply succeeds or is refused | The inline outcome fades in rising 4, `BASE`; an uncertain outcome keeps its exact retry action visible | Appears |

Sound: none. Precept is a quiet developer tool.

## 10. Words

Voice: plain, exact, calm. Name the object and the result. No "successfully", no
exclamation marks, no "Are you sure". Ellipsis (`…`) on commands that open a dialog
or need more input. Sentence case in English.

| Concept | English | 简体中文 | Never |
| --- | --- | --- | --- |
| The local service | daemon | Daemon | server, backend |
| Personal store | Profile | Profile | database, account |
| A checkout Precept knows | project | 项目 | workspace, repo (in UI copy) |
| An agent's proposal | suggestion | 建议 | request, ticket |
| Accept a suggestion | Confirm | 确认 | Approve, OK |
| Daemon status | Connected, Reading…, Unreachable | 已连接、读取中…、无法连接 | Online, Healthy |

Errors say what happened and the next step: *"The WSL daemon is not reachable. Start
it inside WSL, then Reconnect."* Success toasts name the new state only when it is
not already visible.

## 11. Keyboard, shortcuts and accessibility

Every action is reachable by keyboard: Tab order follows the screen, arrows move
within groups, Enter and Space activate, Escape closes the top layer. Focus is
always visible (the `primary` ring) and returns to the trigger after an overlay.
Every icon-only control has a name; states (selected, disabled, busy, expanded) are
exposed, not only drawn.

**Automation identity is separate from language.** Shared controls carry static,
English `test_id` values for durable navigation and primary actions. On Windows NSH
exposes these as UI Automation `AutomationId`; tests use `id:<test-id>` and native
UIA scripts locate by `AutomationId` plus `ControlType`, never by a localized visible
name. Accessible names still localize for screen readers. Never derive an automation
id from project, preference or other runtime data.

**Shortcuts live in one panel, not on pages.** The catalog is
`apps/core/src/keys.rs`: every action has a stable id, a group (General, Navigation,
Review project), a label and its default keystrokes. Every binding goes
through `shortcuts::bind`, so a change takes effect at once. Pages do not print
shortcut lists.

- **Open it** with `Ctrl+/` (`⌘/`) or `F1`, the keyboard button beside the sidebar's
  status row, or Settings → Application → Keyboard shortcuts…. It is a wide sheet (600) from the
  trailing edge.
- **Rows:** the action's name (it wraps), its keys as keycaps in a fixed lane (a
  second spelling after a muted "or"; two spellings of one key show once), and
  **Change** in a fixed actions lane, with **Reset** (an icon) once it is custom. A
  custom shortcut carries a `Custom` badge. A filter matches names and keys.
- **Recording:** Change turns the keys lane into a `primary`-edged recorder ("Press
  the new keys · Esc cancels") that captures every key. No shortcut is bound while it
  records. A keystroke needs Ctrl, Alt or the command key (F1–F12 alone are allowed);
  one the system reserves or another action uses is refused under the row, naming
  that action. Escape stops recording and leaves the panel open; Escape again closes
  it.
- **Saved** as overrides in `settings.toml` (`[shortcuts]`, id = keystroke). Reset all
  clears them. Escape is fixed and not listed.

## 12. Platforms

| Family | Adaptation |
| --- | --- |
| Desktop (Windows HWND, Linux, macOS) | The design above. Own title bar; drag region; caption buttons from the theme |

## 13. Where it lives

| Concern | File |
| --- | --- |
| Theme values and contrast test | `vendor/nsh-ui/crates/palette/src/operator.rs`, `apps/core/src/appearance.rs` |
| Custom theme derivation, OKLCH and contrast math | `vendor/nsh-ui/crates/palette/src/operator/custom.rs`, `vendor/nsh-ui/crates/color/src/lib.rs` |
| Window material (system backdrop) | `src/material.rs` |
| Semantic palette and washes | `src/ui/tokens.rs` |
| Radii, type, sizes, layout widths | `src/ui/scale.rs` |
| Motion tokens and helpers | `src/ui/motion.rs` |
| Icon family | `src/ui/icons.rs`, `src/ui/icon.rs` |
| Controls | `src/ui/*.rs` |
| Gallery | `src/ui/gallery.rs` (`PRECEPT_UI_GALLERY=1`) |
| Illustrations in this file | `design/*.svg` (documentation only; never loaded by the app) |

## 14. Done means

A screen change is finished when, in the running Desktop app in Graphite light and
dark: the NSH Design Guides' finishing checklist passes group by group; every line of
the screen's motion inventory was seen (and seen to stop under reduced motion); the
main task completes by keyboard alone; and nothing that appears for a moment moves
the page.
