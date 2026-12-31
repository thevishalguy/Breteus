# Design extraction

Source: `stitch_custom_black_os_ui/monolithos_design_system.md` and the six example screens beside it.
Encoded in `crates/breteus-theme/src/lib.rs`; runtime overrides in `/etc/breteus/theme.toml`, then `~/.config/breteus/theme.toml`.

## Tokens

| Group | Values |
|---|---|
| Canvas hierarchy | primary / lowest `#050505`, surface `#0B0A09`, low `#12110F`, container `#181614`, high `#201D1A`, highest `#2A2622` |
| Text | on-primary `#F5F5F4`, on-surface `#F2EFE9`, variant `#A8A095` |
| Lines | outline-variant `#2C2823` (every 1px divider), outline `#5C554C` |
| Accent | `#F59E0B`, ink `#050505`, container `#3B2806` (user-overridable; ink and container are derived) |
| Status | success `#10B981`, warning `#F59E0B`, error `#F87171`, info/tertiary `#38BDF8` |
| Type | Outfit 600 (display 64, headline 28/20), Work Sans 400–600 (title 16, body 14/12, label 13/12), Source Code Pro 400–500 (13/12); tabular numerals |
| Spacing | 4 · 8 · 12 · 16 · 24 · 32 |
| Radius | 2px everywhere; full only for status dots and window controls |
| Elevation | tonal steps plus 1px lines; no shadow, no blur |
| Motion | state 80ms ease-out; enter 160ms `cubic-bezier(.2,0,0,1)`; exit 120ms `cubic-bezier(.3,0,1,1)` |
| Wallpaper | concrete image under a 65–70% `#050505` scrim; image opacity 20% desktop, 35% lock |

Fixed sizes read from the screens: system bar 36px, taskbar 48px, title bar 40px, toolbar 40px, taskbar controls 32px,
window controls 12px circles with 8px gaps, switch 44×24 with a 16px square knob, meters 6–8px.

## Screens → components

| Screen | Component | Notes |
|---|---|---|
| `boot_screen` | Plymouth theme `breteus`, GRUB theme | 72px mark, 256×6 bar |
| `lock_screen` | `breteus-greeter` (login and `--lock`) | clock hero, 448px auth card, status bar, power footer |
| `home_screen` | `breteus-shell` desktop layer | pinned apps as desktop icons only, at the user's request (the design has a greeting, recent files, clock and actions) |
| `desktop_workspace` | `breteus-shell` bars; `breteus-notepad`, `breteus-terminal`, `breteus-files`; `breteus-dialog` (security prompt); `breteus-taskmgr` (telemetry) | top bar reduced to user, workspace, network and battery; syntax colours: keyword accent, type info, string success |
| `app_launcher` | `breteus-shell` Start menu and search | 768px panel, 4-column pinned cards, user/power footer |
| `control_center_settings` | `breteus-settings`; `breteus-shell` control center | 1/3 sidebar, switch rows, quick tiles, power profile segment |

## Where the brief and the spec disagree

| Topic | Decision |
|---|---|
| Brief: rounded corners, spring motion, blur. Spec: 0–2px, "nothing bounces", no blur | Spec wins, because the brief says to follow it strictly |
| Spec prose: 56px left dock. All six screens: 48px bottom taskbar | Bottom taskbar by default; left/right/top are settings |
| Boot bar is white with status text in the screen; brief wants accent and text-free | Accent bar, no text |
| Screens say "Monolith" and show sample data (deadlines, jobs, LUKS2) | "Breteus"; every value shown is live, and items with no data source are omitted |
