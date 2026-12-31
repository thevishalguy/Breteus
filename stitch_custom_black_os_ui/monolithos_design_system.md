---
name: "Breteus"
description: "An obsidian-black, zero-radius desktop OS design system built for students and programmers, pairing stark architectural precision with warm amber phosphor accents."
---

## Overview

MonolithOS is a distraction-free, keyboard-driven desktop operating system crafted for computer science students, researchers, and software engineers. Its visual identity rejects glossy desktop clutter in favor of a disciplined, obsidian-black canvas punctuated by warm amber phosphor highlights and crisp 1px structural dividers.

The aesthetic blends **Zero-Radius Brutalism** with **Minimalist Technical Precision**: sharp 0px–2px architectural corners, flat tonal layering, tabular monospace telemetry, and clear typographic hierarchy between geometric display headers (`Outfit`), neutral UI labels (`Work Sans`), and code/terminal buffers (`Source Code Pro`).

## Colors

MonolithOS is anchored by **Black** (`#050505`) as its primary color—defining the OS shell, active window frames, dock rail, and primary action surfaces. **Obsidian** (`#0B0A09`) forms the base desktop canvas, stepping outward through warm graphite container tiers (`#141311`, `#1B1917`, `#24211D`) so light text remains crisp without halation. **Amber Phosphor** (`#F59E0B`) serves as the high-visibility accent for active focus indicators, running build status, and key system toggles.

- **Primary (Black):** `#050505` with `#F5F5F4` foreground text, used for the OS shell, primary window chrome, and high-contrast action controls.
- **Surface & Containers:** Deep obsidian (`#0B0A09`) and warm graphite (`#141311` to `#24211D`) establish hierarchy through subtle tonal steps and 1px hairline dividers (`#2E2A25`).
- **Accent (Amber Phosphor):** `#F59E0B` with `#050505` dark ink, reserved for active workspace indicators, focus rings, live compiler/timer states, and primary switches.
- **Semantic Status:** Emerald (`#10B981`) for passing tests and connected networks, Amber (`#F59E0B`) for warnings and active focus, and Coral Red (`#F87171`) for errors or destructive actions.

```yaml
colors:
  primary: "#050505"
  on-primary: "#F5F5F4"
  primary-container: "#181715"
  on-primary-container: "#F5F5F4"
  secondary: "#24211D"
  on-secondary: "#E7E2DC"
  accent: "#F59E0B"
  on-accent: "#050505"
  accent-container: "#3B2806"
  on-accent-container: "#FCD34D"
  tertiary: "#38BDF8"
  on-tertiary: "#050505"
  surface: "#0B0A09"
  surface-container-lowest: "#050505"
  surface-container-low: "#12110F"
  surface-container: "#181614"
  surface-container-high: "#201D1A"
  surface-container-highest: "#2A2622"
  on-surface: "#F2EFE9"
  on-surface-variant: "#A8A095"
  outline: "#5C554C"
  outline-variant: "#2C2823"
  success: "#10B981"
  on-success: "#050505"
  warning: "#F59E0B"
  on-warning: "#050505"
  error: "#F87171"
  on-error: "#050505"
  shadow: "#000000"
  scrim: "#000000"
```

## Typography

MonolithOS pairs **Outfit** for geometric OS titles, lock-screen clocks, and section headers with **Work Sans** for crisp UI controls, menus, and settings descriptions, and **Source Code Pro** for terminal output, file paths, keyboard shortcuts, and live system telemetry. All numeric readouts (clocks, CPU/RAM percentages, battery, and timestamps) use `tabular-nums`.

```yaml
typography:
  display-lg:
    fontFamily: "Outfit"
    fontSize: 64px
    fontWeight: 600
    lineHeight: 68px
    letterSpacing: -1.5px
  display-lg-mobile:
    fontFamily: "Outfit"
    fontSize: 32px
    fontWeight: 600
    lineHeight: 36px
    letterSpacing: -0.5px
  headline-lg:
    fontFamily: "Outfit"
    fontSize: 28px
    fontWeight: 600
    lineHeight: 34px
    letterSpacing: -0.5px
  headline-md:
    fontFamily: "Outfit"
    fontSize: 20px
    fontWeight: 600
    lineHeight: 26px
    letterSpacing: -0.25px
  title-md:
    fontFamily: "Work Sans"
    fontSize: 16px
    fontWeight: 600
    lineHeight: 22px
    letterSpacing: 0px
  body-md:
    fontFamily: "Work Sans"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: 0px
  body-sm:
    fontFamily: "Work Sans"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 16px
    letterSpacing: 0px
  label-lg:
    fontFamily: "Work Sans"
    fontSize: 13px
    fontWeight: 500
    lineHeight: 18px
    letterSpacing: 0.25px
  label-sm:
    fontFamily: "Work Sans"
    fontSize: 12px
    fontWeight: 600
    lineHeight: 14px
    letterSpacing: 0.5px
  mono-md:
    fontFamily: "Source Code Pro"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: 0px
  mono-sm:
    fontFamily: "Source Code Pro"
    fontSize: 12px
    fontWeight: 500
    lineHeight: 16px
    letterSpacing: 0.25px
```

## Layout & Spacing

Desktop screens (`1280px+`) use a **12-column architectural grid** anchored by a slim `56px` left vertical dock rail and a `36px` top system bar. Inside workspaces, windows tile or float with clean `16px` gutters and `1px` hairline borders. A strict `4px` base unit (`4px`, `8px`, `12px`, `16px`, `24px`, `32px`) governs all padding and gaps.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 12px
  gutter-lg: 16px
  gutter-xl: 24px
  section: 32px
  page-margin: 24px
```

## Elevation & Depth

MonolithOS uses **tonal layers and stark 1px grid dividers** (`outline-variant: #2C2823`) instead of heavy drop shadows or frosted glass blurs. The desktop canvas sits at `#0B0A09`, the dock and top bar sit at `#050505`, active windows sit at `#12110F` with a crisp `1px` border, and interactive controls step up to `#181614` and `#201D1A`. Active focus is signaled by a `1px` `#F59E0B` amber border or indicator bar rather than soft glow shadows.

## Shapes

The shape language is **Zero-Radius Brutalist**: windows, cards, buttons, and inputs use sharp `0px` to `2px` architectural corners so every pane locks tightly into the grid. Only tiny status dots use `full` (`9999px`).

```yaml
rounded:
  none: 0px
  sm: 2px
  DEFAULT: 2px
  md: 2px
  lg: 2px
  full: 9999px
```

## Motion & Micro-interaction

Motion is immediate, mechanical, and restrained. Hover and focus transitions snap within `80ms`, while overlays like the App Launcher or Control Center enter in `160ms` with crisp deceleration. Nothing bounces or loops decoratively, and `prefers-reduced-motion` is honored everywhere.

```yaml
motion:
  state-change:
    duration: 80ms
    delay: 0ms
    timingFunction: ease-out
  surface-enter:
    duration: 160ms
    delay: 0ms
    timingFunction: cubic-bezier(0.2, 0, 0, 1)
  surface-exit:
    duration: 120ms
    delay: 0ms
    timingFunction: cubic-bezier(0.3, 0, 1, 1)
```

## Voice & Content Strategy

Copy is **concise, technical, and direct**—written for developers and students who prefer clarity over marketing fluff.
- **Capitalisation:** Sentence case for all settings descriptions and notifications; concise title case or lowercase command names (`nvim`, `cargo build`, `git status`) for developer tools.
- **Action Labels:** Verb-first or command-paired (`Lock Session`, `Open Terminal`, `Run Tests`, `Toggle Focus`).
- **Numbers & Telemetry:** Always `tabular-nums` with explicit units (`18.4 GB / 32 GB`, `94%`, `14:28`).

## Components

Component implementations live as individual HTML sticker sheet files in
`components/`. Each file contains the canonical, styled HTML components with
`<!-- COMPONENT: name -->` comment markers. Read each file before use.

- **Button** → `@components/button.html` — `button-primary`, `button-icon`, `button-with-icon`
- **Card** → `@components/card.html` — `card-elevated`, `card-action`, `card-interactive`, `card-interactive-2`
- **Input Field** → `@components/input-field.html` — `input-field-text`, `input-field-icon`
- **Toggle** → `@components/toggle.html` — `toggle-standard`, `toggle-label`, `toggle-description`
- **Typography** → `@components/typography.html` — `typography-display`, `typography-body`, `typography-label`
