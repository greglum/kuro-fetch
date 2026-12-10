# Kuro Fetch Apple Design System

Kuro Fetch is a local-first macOS weekly planner and iOS-ready companion kit in a dense-workbench register for fitting tasks around meetings, focusing on today's work, and reviewing what to carry forward. It rejects four-card review KPI grids, decorative left-border stripes, plain-fact pills, and tracked uppercase section headers.

Built on [`Shelfwake`](https://github.com/greglum/shelfwake) (`v0.1.0`), wrapped in [KuroTheme.swift](../Packages/KuroFetchKit/Sources/KuroFetchKit/Theme/KuroTheme.swift) with four curated surfaces (`slate`, `oceanic`, `linen`, `cedar`), `light` / `dark` / `system` color schemes, `comfortable` and `compact` densities, and macOS high contrast (`AccessibilityContrast.increased`).

## Interaction and Layout Principles

- **Quiet navigation rail:** 216pt left sidebar above 760pt width (and compact top bar plus slide-over navigation drawer on narrower viewports), with muted inactive labels, grouped Views and Tools sections, elevated active row selection, and a bottom utility strip (`Settings` + quick `Light`/`Dark` toggle).
- **Responsive two-band week layout:** Five focused weekday columns (Monday through Friday) across the primary band (`5 -> 3 -> 2 -> 1` columns as width narrows), paired with a lower Triage and Weekend shelf (`7:5` weighted horizontal split above `700pt`, stacked cleanly below `700pt`) before shrinking text or overflowing horizontally.
- **Direct drag insertion feedback:** 2px ring insertion line between block rows during drag reordering across days.
- **Native modal sheets and harness capture:** Interactive runs present native SwiftUI `.sheet(item:)` modals with Escape dismissal and scoped focus; headless harness runs render modals inside a centered overlay so full-surface PNG captures include the active sheet.
- **Zero WebKit text rendering:** Inline CommonMark (`**bold**`, `*italic*`, inline code, `[label](url)`) renders through custom pure-SwiftUI parsing in [InlineMarkdown.swift](../Packages/KuroFetchKit/Sources/KuroFetchKit/Text/InlineMarkdown.swift), restricting schemes to `https://`, `http://`, `mailto:`, and `obsidian://open?`.
- **Calm motion at state changes:** Shelfwake spring and ease curves for completion checkboxes, focus progress, and drag states, honoring `@Environment(\.accessibilityReduceMotion)`.
- **Earned celebrations:** `KuroCelebrationOverlay` ([KuroCelebrationView.swift](../Packages/KuroFetchKit/Sources/KuroFetchKit/Components/KuroCelebrationView.swift)) draws a short, deterministic particle burst in a native SwiftUI `Canvas` only when you clear Today, mark a week reviewed, or finish a Focus session. Particles use theme roles (`primary`, `accent`, `success`, `warning`), never block input (`allowsHitTesting(false)`), stay hidden from VoiceOver, and are skipped entirely under `accessibilityReduceMotion` and in harness runs. `KuroFeedbackPlayer` adds a gentle haptic, plus a sound cue only when the `soundEffects` setting is on.
- **Menu bar Today popover:** A 340x420pt transient `NSPopover` (`apps/apple/Sources/MenuBarTodayPopoverView.swift`) resolves the same `KuroTheme` as the main window (surface, light or dark, high contrast) and shows the date, open and done counts with a planned-versus-`dayHours` bar, the active Focus timer, one-click Done rows, an inline add field, and Quick Capture and Open buttons. Every icon button has an accessibility label. With no current week it shows "Nothing planned for today yet" and writes nothing.

## Surfaces, Semantic Roles, and Typography

- **Surfaces:** Defaults to `slate` (`#edf1f3` light / `#131b20` dark canvas, `#ffffff` / `#1c272e` card surface, `#e3e9ec` / `#0e1519` rail) for dense workbench scanning, with three alternatives in Settings: `oceanic` (`#f7f5ed` light / `#091518` dark), `linen` (warm archival paper with espresso ink, `#f8f4ec` light / walnut `#181512` dark), and `cedar` (Pacific Northwest sage-stone with slate-forest ink, `#eef2ed` light / evergreen slate `#101916` dark). `linen` and `cedar` are local curated palettes in [KuroSurfaces.swift](../Packages/KuroFetchKit/Sources/KuroFetchKit/Theme/KuroSurfaces.swift); Shelfwake-only consumers map them to `oceanic` and `slate`.
- **Semantic Color Discipline (`KuroTheme` / `Shelfwake`):**
  - **Deep teal (`primary`) & focus (`ring`):** Primary actions, Today top rail and date capsule, active navigation chips, checked task fills, focus timer highlight, and keyboard focus outlines.
  - **Ocean blue (`accent`):** Calendar events and scheduled meeting capacity segments.
  - **Amber (`warning`):** Carried-item badges (`carries`), neglected goal markers, Activity Revert indicators, Workback late task bars/warnings, and overloaded capacity bars.
  - **Red (`danger`):** Strictly destructive actions and validation errors.
  - **Violet (`ai`):** AI attribution text for both external MCP clients (`mcp:<client>`) and in-app Ask Kuro providers (`ai:<provider>`).
  - **Green (`success`):** Completed Workback schedule state. Goal hues follow fixed categorical ordering (`primary`, `accent`, `success`, `warning`, `goalKelp`, `input`) with dot and tinted capsule chips.
- **Typography:** System UI and monospace fonts with tabular numerals (`monospacedDigit()`) for durations, counts, dates, and shortcut legends. Reserve pills for carries, overload, goal tags, and errors. Actor labels use regular casing and semibold weight.
- **Weekly Review:** Opens with a summary strip for completion and planned time against capacity, followed by Stale Items (2+ carries), selectable Close Day preview and confirm controls, Goal Balance bars, and copyable Weekly Digest.
- **Today Emphasis:** 3pt top `primary` rail and solid `primary` date pill with `primaryForeground` text.

## Contrast & Responsive Guarantees

- Every `slate`, `oceanic`, `linen`, and `cedar` surface combination across Light, Dark, and High Contrast (`colorScheme`, `contrast`) maintains at least 4.5:1 contrast for `foreground`/`mutedForeground` against canvas/surface/elevated backgrounds, at least 3.0:1 for interactive outlines (`input`, `ring`) and UI semantic colors across all modes, and at least 3.0:1 for card `border` in High Contrast mode (verified in [FoundationTests.swift](../Packages/KuroFetchKit/Tests/KuroFetchKitTests/FoundationTests.swift)).
- Responsive breakpoints at `960pt`, `760pt`, `700pt`, `620pt`, and `460pt` keep `1280x840`, `900x700`, and `390x844` surfaces free of clipping or horizontal overflow.

## Brand Mark and Kuro Mascot

- Kuro's painted miniature schnauzer portrait (`logo-round-{64,128}.webp` in the sidebar/navigation bar and app icon assets in `apps/apple/Resources`) is always loaded directly from bundled WebP/PNG resources, never redrawn as vector geometry.
- `KuroPupView` (`Components/KuroPupView.swift`, `Resources/pup-*.webp`) renders four canonical moods using cached `CGImage` frames decoded once with `OSAllocatedUnfairLock`:
  - `happy` (ball toss): `TodayView` empty state, `ReviewView` clean slate, `AskKuroSheet` loading state, and `KuroShellView` initial load.
  - `resting` (calm breathing + ball nudge): `TodayView` all-tasks-done celebration, `BacklogView` empty state, and `ArchiveView` empty state.
  - `puzzled` (curious head tilt + bounce): `SearchPaletteSheet` zero matches and `WorkbackView` empty timeline.
  - `sorry` (sympathetic sigh): `KuroShellView` load error and `AskKuroSheet` failures.
- All mascot views are decorative (`.accessibilityHidden(true)`), one active foreground figure is permitted at a time via `PupVisibilityCoordinator`, animation settles within ~3.6s, and reduced motion pins the static first frame.
- `KuroSidebarPeekView` displays at the bottom of the desktop sidebar rail (`> 760pt` width, `>= 640pt` height) and automatically tucks away whenever an active page or modal mascot (`pupCoordinator.hasActivePagePup`) is visible.
