# Kuro Fetch Desktop Design System

Kuro Fetch is a local-first macOS planner in a dense-workbench register for fitting tasks around meetings, focusing on today's work, and reviewing what to carry forward. It rejects four-card review KPI grids, decorative left-border stripes, plain-fact pills, and tracked uppercase section headers.

Built on [`@greglum/shelfwake`](https://github.com/greglum/shelfwake) (`v0.1.0`), consuming `@greglum/shelfwake/shelfwake.css` with `applyShelfwakeTheme` for `data-surface="slate" | "oceanic"`, `data-theme="light" | "dark"` (omitted for system), and `data-density="comfortable" | "compact"`. Shelfwake omits attributes that match its defaults: `data-surface` is omitted for `oceanic` and `data-density` is omitted for `comfortable`.

## Interaction and Layout Principles

- **Quiet navigation rail:** 224px left sidebar with muted inactive labels, grouped Views and Tools sections, elevated active row selection, and a compact bottom utility bar (`Settings` + quick theme toggle).
- **Responsive two-band week layout:** The 5-day weekday grid reflows cleanly (`5 -> 3 -> 2 -> 1` columns) and the lower Triage and Weekend shelf reflows (`7fr / 5fr -> 1fr`) before shrinking text or overflowing horizontally.
- **Direct drag insertion feedback:** 2px `--ring` insertion line with a left circle dot on `.block-row.drop-before` and `.block-row.drop-after` during drag reordering.
- **Modal focus ownership:** Native `<dialog class="kf-dialog">` elements with automatic focus entry, Escape cancel, backdrop click dismissal, and focus restoration to the opener.
- **Motion at state changes:** Short 120ms to 180ms `--sw-ease-calm` transitions for checkbox fills, card elevation, capacity bars, and dialog entrance; disabled under `prefers-reduced-motion: reduce`.

## Surfaces, Semantic Roles, and Typography

- **Surfaces (`data-surface`)**: Defaults to `slate` (`#edf1f3` light / `#131b20` dark canvas, `#ffffff` / `#1c272e` surface cards, `#e3e9ec` / `#0e1519` rail) for dense workbench scanning, with an optional `oceanic` (`#f7f5ed` light / `#091518` dark) surface toggle in Settings.
- **Semantic Color Discipline (`shelfwake.css`)**:
  - **Deep teal (`--primary`) & focus (`--ring`)**: Primary actions, Today rail and date badge, active navigation count chips, checked task fills, focus row border, goal fallback, and keyboard focus outlines.
  - **Ocean blue (`--accent`)**: Calendar events (`.block-row.event`) and scheduled meeting capacity segments (`--cap-meetings`).
  - **Amber (`--warning`)**: Carried-item pills (`.meta-pill.carry`), Activity Revert status, Workback late task bars and warnings, and overloaded capacity bars and tags (`.over`).
  - **Red (`--danger`)**: Strictly destructive hover/actions (`.icon-btn.danger`) and validation errors (`.meta-pill.error`).
  - **Violet (`--ai`)**: AI attribution text (`.actor-badge.mcp`) for both MCP clients (`mcp:<client>`) and in-app `Ask Kuro` providers (`ai:<provider>`).
  - **Green (`--success`)**: Completed Workback badges (`.status-badge.done`). Goal hues use distinct categorical tokens so no two `GOAL_HUES` entries share a swatch (`--goal-kelp` uses its own bronze tone).
- **Typography** uses Shelfwake's offline UI and monospace stacks. Page titles carry context. Use a muted, sentence-case `.eyebrow` for dates or details the title does not cover.
- **Metadata** uses plain, muted text with tabular numbers for durations, counts, dates, and keyboard legends. Reserve metadata pills for carries, overload, and errors. Actor labels use regular casing and weight 600.
- **Week objectives and Today focus** use a rounded 1px border on `--elevated` and `--surface`, respectively. The sidebar mark is Kuro's round painted portrait on teal (`24px` circle with a 1px `--foreground` 14% ring).
- **Weekly Review** opens with one strip for task completion and planned time against capacity. The stale-items list and Close Day controls come next.
- **Two-Band Week Silhouette**:
  - **Weekday Grid (`.weekday-grid`)**: 5 equal columns (Monday to Friday), with stacked per-day capacity progress bars (`.day-cap-track`) separating scheduled meetings (`--cap-meetings`) from tasks (`--cap-tasks` or `--warning` when overloaded) and separating `Schedule` blocks from `Tasks`.
  - **Triage & Weekend Shelf (`.week-shelf`)**: Wider `Notes & Carry-ins` landing pad (`7fr`) paired with `Weekend` (`5fr`, `--elevated`).
  - **Today Emphasis**: 3px top `--primary` rail and solid `--primary` date pill with `--primary-foreground` text.
- **Density (`data-density`)**: `comfortable` (`--sw-font-size-body`: 14px, 12px grid gap) and `compact` (`--sw-font-size-body`: 13px, 9px grid gap, tighter row padding).

## Contrast & Responsive Guarantees

- All Shelfwake `slate` and `oceanic` modes (plus `prefers-contrast: more`) maintain at least 4.5:1 contrast for body and `--muted-foreground` text, and at least 3:1 for controls, unchecked checkbox `--input` outlines, and `--ring` focus indicators.
- Responsive breakpoints at `1120px`, `960px`, `900px`, `860px`, `760px`, and `640px` ensure zero horizontal overflow at `1280px`, `900px`, and `390px`.

## Class Contract for React Components

- **Shell & Sidebar (`shell.css`)**: `.app-shell`, `.sidebar`, `.brand-row`, `.brand`, `.brand-mark`, `.nav-group`, `.nav-section-label`, `.nav-list`, `.nav-item`, `.nav-item.active`, `.nav-item-label`, `.nav-count`, `.sidebar-bottom`, `.sidebar-foot`, `.sidebar-settings-btn`, `.content`, `.notice-region`, `.notice`, `.loading`.
- **Native Dialogs (`shell.css`)**: `dialog.kf-dialog`, `.kf-dialog-head`, `.kf-dialog-body`, `.kf-dialog-foot`.
- **Week Grid & Views (`week-grid.css`, `views.css`)**: `.week-view`, `.week-head`, `.eyebrow`, `.week-title`, `.objective-callout`, `.objective-input`, `.week-tools`, `.week-cap-strip`, `.week-cap-track`, `.week-meta`, `.tool-row`, `.toolbar-divider`, `.week-actions-wrap`, `.week-actions-menu`, `.week-action-item`, `.weekday-grid`, `.week-shelf`, `.day-card`, `.day-card.today`, `.day-card.drag-over`, `.day-card.shelf-notes`, `.day-card.shelf-weekend`, `.day-head`, `.day-head-top`, `.day-head-meta`, `.day-name`, `.day-date-badge`, `.day-cap-track`, `.day-cap-seg`, `.day-subhead`, `.day-blocks-area`, `.today-view`, `.today-grid`, `.today-focus-bar`, `.focus-clock`, `.today-task-row`, `.duration-pills`, `.duration-pill`, `.capture-preview`, `.capture-chip`, `.actor-badge`, `.activity-row`, `.status-badge`, `.ai-provider-list`, `.ai-provider-row`, `.ai-provider-main`, `.ai-command-row`, `.ai-code-line`, `.ai-proposal-list`, `.ai-proposal-item`, `.review-summary`, `.balance-bar`, `.balance-segment`, `.backlog-view`, `.archive-list`, `.archive-row`, `.workback-view`, `.workback-row`, `.workback-track`, `.workback-bar`.
- **Blocks & Controls (`controls.css`)**: `.block-list`, `.block-list.schedule-list`, `.block-row`, `.block-row.done`, `.block-row.event`, `.block-row.drop-before`, `.block-row.drop-after`, `.check`, `.check.checked`, `.row-marker`, `.row-body`, `.row-text`, `.row-input`, `.add-form`, `.add-input`, `.row-meta`, `.meta-text`, `.meta-pill.carry`, `.meta-pill.over`, `.meta-pill.error`, `.goal-chip`, `.row-actions`, `.icon-btn`, `.icon-btn.danger`, `.ghost-btn`, `.ghost-btn.active-chip`, `.kbd-hint`, `.kbd-legend`, `.shortcut-status`, `.settings-section`, `.settings-label`, `.segment`, `.swatch-row`, `.swatch`, `.palette-list`, `.palette-item`, `.palette-meta`, `.palette-empty`, `.done-text`, `.goal-form`, `.goal-item`, `.goal-dot`.
- **Shared Utilities**: `.section-card`, `.tool-row.spread`, `.tool-row.end`, `.field-grow`, `.row-body-flex`, `.input-compact`, `.input-auto`, `.activity-row .row-text`.

## Brand Mark and Kuro Mascot

- Any app named for **Kuro** uses Kuro's painted miniature schnauzer portrait on teal (`public/images/brand/logo-round-{64,128}.webp` in the sidebar and squircle-masked painted icon in `src-tauri/icons/icon.png`), never an SVG redraw of his portrait.
- The animated `KuroPup` figure (`KuroPup.tsx`, `mascot.css`, `public/images/mascot/pup-*.webp`) supports four canonical moods:
  - `happy` (ball toss): `TodayView` all-tasks-done celebration, the `AskKuroModal` loading state, and loading fallback (`App.tsx`).
  - `resting` (calm breathing + ball nudge): `TodayView`, `BacklogView`, `ArchiveView`, and `ReviewView` empty states.
  - `puzzled` (curious head tilt + bounce): zero-match `SearchPalette` and empty `WorkbackView` draft states.
  - `sorry` (sympathetic sigh): fatal week load error (`App.tsx`) and `AskKuroModal` failures.
- Every figure is strictly decorative: `aria-hidden="true"`, empty `alt=""`, `pointer-events: none`, one-figure lock via `document.documentElement.dataset.pagePup`, CSS transforms plus `step-end` eye frames settling within 3.6s, and static first frame under `prefers-reduced-motion: reduce`.
- `KuroSidebarPeek` sits cleanly inside `.sidebar-bottom` above `.sidebar-foot` (hidden below `760px` width or `640px` height and automatically tucked away whenever `:root[data-page-pup]` is active), keeping one animated Kuro visible at a time with zero occlusion over cards or multi-column grids.
