# Design language

Arca's look is not a theme bolted onto widgets: it is a small set of tokens the
views must spend, so a dialog, a row and a settings group look like one product.

## Type

Four steps, no raw sizes:

| Step | Where it is spent |
| --- | --- |
| `text_xs` | hints, ages, provenance lines, advanced-mode facts, empty-state helpers (58 uses) |
| `text_sm` | row titles and metadata, buttons, field labels, the corpus of the interface (32 uses) |
| `text_lg` | section titles: Discover, Library, Updates, Tasks, Settings, collection cards (13 uses) |
| `text_xl` | the one collection card heading, the largest type in the product (1 use) |

Every size comes from `gpui_component`'s scale (`text_xs`, `text_sm`, `text_lg`,
`text_xl`); `crates/arca-app/src/shell.rs` contains no `text_size` call and no
numeric font size. Weight carries hierarchy inside a step — `SEMIBOLD` for titles,
`MEDIUM` for interactive labels, regular for prose — never a size jump.

## Colour

Only semantic names from the theme (`theme.background`, `theme.secondary`,
`theme.muted_foreground`, `theme.success`, `theme.danger`, `theme.warning`,
`theme.border`, `theme.accent`). A colour that encodes news (a task state) uses the
same token as the sentence next to it, so colour is never the only signal.

## Space

`gap_1` / `gap_2` / `gap_3` inside a group, `gap_4` between groups, `p_3` / `p_4`
for surfaces, `rounded(px(6.))` for rows and `rounded(px(8.))` for panels. A nested
card inside a card is a smell: settings groups sit directly on the section, not in
a second surface.

## Materials

Solid, Acrylic and Mica are chosen by the user in Settings and map to
`gpui::WindowBackgroundAppearance` (`crates/arca-app/src/material.rs`). Text and
borders assume the material can be dark or light, so contrast is checked against
both; the sidebar's own surface stays opaque so the navigation never sits on
moving wallpaper.

## Motion

Motion is limited to what explains a change: focus rings, hover fills, the
docked operation card appearing, and progress that the provider actually reports.
Nothing loops. A percentage appears only when the manager reports one; otherwise
the bar is indeterminate and the sentence says so.

## Wording

Interface sentences are localized (`crates/arca-app/src/i18n.rs`, en + zh-CN) and
say what will happen, not what the code does. Embedded diagnostics from a package
manager stay in its own language inside a translated sentence — a translated
`winget` error would be a second, invented message.