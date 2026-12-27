---
version: alpha
name: Ubac
description: >-
  Snow bulletin for every ski resort, run by run. Direction "Bulletin", palette "Piste noire":
  near-black bands, white pages, one red accent, very large numbers.
colors:
  primary: "#111315"
  on-primary: "#FFFFFF"
  primary-hover: "#25292E"
  accent: "#FF4D4F"
  on-accent: "#111315"
  accent-text: "#B3261E"
  background: "#FFFFFF"
  surface: "#F0F1F3"
  surface-dark: "#25292E"
  text: "#111315"
  text-muted: "#555B63"
  text-on-dark-muted: "#D0D4D9"
  border: "#D3D6DA"
  piste-novice: "#1E8E4A"
  piste-easy: "#1D6FE0"
  piste-intermediate: "#D4322A"
  piste-advanced: "#111111"
  piste-other: "#B45309"
  lift: "#4A5D78"
typography:
  display-figure:
    fontFamily: "Bricolage Grotesque"
    fontSize: "300px"
    fontWeight: 800
    lineHeight: 0.82
    letterSpacing: "-0.05em"
  display:
    fontFamily: "Bricolage Grotesque"
    fontSize: "160px"
    fontWeight: 800
    lineHeight: 0.9
    letterSpacing: "-0.05em"
  headline-lg:
    fontFamily: "Bricolage Grotesque"
    fontSize: "80px"
    fontWeight: 800
    lineHeight: 0.95
    letterSpacing: "-0.04em"
  headline-md:
    fontFamily: "Bricolage Grotesque"
    fontSize: "44px"
    fontWeight: 800
    lineHeight: 1
    letterSpacing: "-0.03em"
  headline-sm:
    fontFamily: "Bricolage Grotesque"
    fontSize: "28px"
    fontWeight: 800
    lineHeight: 1.1
    letterSpacing: "-0.02em"
  lead:
    fontFamily: "Bricolage Grotesque"
    fontSize: "44px"
    fontWeight: 600
    lineHeight: 1.5
    letterSpacing: "-0.01em"
  row-title:
    fontFamily: "Bricolage Grotesque"
    fontSize: "42px"
    fontWeight: 600
    lineHeight: 1.1
    letterSpacing: "-0.02em"
  stat:
    fontFamily: "Bricolage Grotesque"
    fontSize: "64px"
    fontWeight: 800
    lineHeight: 1
    letterSpacing: "0em"
  body-lg:
    fontFamily: "DM Sans"
    fontSize: "20px"
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: "0em"
  body:
    fontFamily: "DM Sans"
    fontSize: "17px"
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: "0em"
  label:
    fontFamily: "DM Sans"
    fontSize: "17px"
    fontWeight: 700
    lineHeight: 1.5
    letterSpacing: "0em"
  caption:
    fontFamily: "DM Sans"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: "0em"
  overline:
    fontFamily: "DM Sans"
    fontSize: "14px"
    fontWeight: 700
    lineHeight: 1.5
    letterSpacing: "0.08em"
rounded:
  md: "16px"
  lg: "20px"
  xl: "28px"
  full: "99px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "16px"
  lg: "24px"
  xl: "32px"
  2xl: "40px"
  3xl: "56px"
  section: "88px"
  gutter: "24px"
  container: "1240px"
  touch-target: "44px"
components:
  band:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    padding: "0 24px 56px"
  nav-link:
    textColor: "{colors.on-primary}"
    typography: "{typography.body}"
    height: "44px"
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    typography: "{typography.label}"
    rounded: "{rounded.full}"
    padding: "0 24px"
    height: "52px"
  button-primary-hover:
    backgroundColor: "{colors.primary-hover}"
    textColor: "{colors.on-primary}"
  button-light:
    backgroundColor: "{colors.background}"
    textColor: "{colors.primary}"
    typography: "{typography.label}"
    rounded: "{rounded.full}"
    padding: "0 24px"
    height: "52px"
  button-light-hover:
    backgroundColor: "{colors.text-on-dark-muted}"
    textColor: "{colors.primary}"
  toggle:
    backgroundColor: "{colors.surface-dark}"
    textColor: "{colors.on-primary}"
    typography: "{typography.label}"
    rounded: "{rounded.full}"
    padding: "0 20px"
    height: "52px"
  toggle-selected:
    backgroundColor: "{colors.background}"
    textColor: "{colors.primary}"
  day-tab:
    backgroundColor: "{colors.surface-dark}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.md}"
    padding: "14px 16px"
    height: "76px"
  day-tab-selected:
    backgroundColor: "{colors.background}"
    textColor: "{colors.primary}"
  search-field:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.primary}"
    typography: "{typography.body}"
    rounded: "{rounded.full}"
    padding: "0 20px"
    height: "52px"
  pill:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text}"
    rounded: "{rounded.full}"
    padding: "8px 16px"
  pill-on-dark:
    backgroundColor: "{colors.surface-dark}"
    textColor: "{colors.on-primary}"
  country-card:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.xl}"
    padding: "28px"
    height: "220px"
  country-card-hover:
    backgroundColor: "{colors.primary-hover}"
    textColor: "{colors.on-primary}"
  country-card-soon:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text-muted}"
    rounded: "{rounded.xl}"
    padding: "28px"
  day-card:
    backgroundColor: "{colors.background}"
    textColor: "{colors.text}"
    rounded: "{rounded.md}"
    padding: "16px 20px"
  day-card-snow:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
  map:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text-muted}"
    rounded: "{rounded.xl}"
  map-marker:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.full}"
    padding: "8px 12px"
  map-marker-hover:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.on-accent}"
  map-marker-level-0:
    backgroundColor: "{colors.background}"
    textColor: "{colors.primary}"
  map-marker-level-1:
    backgroundColor: "{colors.text-on-dark-muted}"
    textColor: "{colors.primary}"
  map-marker-level-2:
    backgroundColor: "{colors.surface-dark}"
    textColor: "{colors.on-primary}"
  map-marker-level-3:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.on-accent}"
  station-row:
    backgroundColor: "{colors.background}"
    textColor: "{colors.text}"
    typography: "{typography.row-title}"
    padding: "18px 0"
  overline:
    textColor: "{colors.accent-text}"
    typography: "{typography.overline}"
  note:
    textColor: "{colors.text-muted}"
    typography: "{typography.caption}"
  note-on-dark:
    textColor: "{colors.text-on-dark-muted}"
    typography: "{typography.caption}"
  divider:
    backgroundColor: "{colors.border}"
    height: "1px"
  piste-dot-novice:
    backgroundColor: "{colors.piste-novice}"
    size: "12px"
  piste-dot-easy:
    backgroundColor: "{colors.piste-easy}"
    size: "12px"
  piste-dot-intermediate:
    backgroundColor: "{colors.piste-intermediate}"
    size: "12px"
  piste-dot-advanced:
    backgroundColor: "{colors.piste-advanced}"
    size: "12px"
  piste-dot-other:
    backgroundColor: "{colors.piste-other}"
    size: "12px"
  piste-dot-lift:
    backgroundColor: "{colors.lift}"
    size: "12px"
  piste-share-bar:
    height: "16px"
    rounded: "{rounded.full}"
---

# Ubac Design System

The source of truth for the interface is `web/style.css`. This file describes it: the tokens above mirror the CSS
custom properties, and the sections below explain the intent. When the two disagree, fix one of them in the same
change.

## Overview

Ubac is a snow bulletin: for each ski resort, the snow on the ground, the fresh snow expected over seven days, the
piste map and the size of the ski area. The direction is called **Bulletin** and the palette **Piste noire**.

The page reads like a printed weather bulletin, not like a dashboard:

- **The number is the picture.** There is no photo and no illustration. Small line icons name the measures of a
  station page (see "Icons"), next to their words, never in place of them. The snow figure of the day is
  set up to 300px tall in red on near-black, and that is the hero of the home page.
- **Two grounds only.** A near-black band opens each page and carries the answer (how much snow, where, when). The
  rest of the page is white and carries the detail.
- **One accent.** Red `#FF4D4F` marks the one thing to read first. Everything else is black, white or gray.
- **Flat and typographic.** Hierarchy comes from size, weight and a 3px black rule, never from shadows or borders
  around boxes.
- **Plain copy, in three languages.** Headings are short sentences that end with a full stop ("La carte des
  pistes.", "The piste map.", "El mapa de pistas."). Every page exists in French, English and Spanish, under `/fr/`,
  `/en/` and `/es/`, with the same layout: a text is a key of the catalogue (`crates/ubac-web/src/i18n/`), never
  a word typed in a template or a script. The examples of this document are the French texts. Class names are
  French in every language (`.bandeau`, `.liste`, `.pilules`).

The emotional target is calm confidence: a reader decides in five seconds whether to go, and trusts the page because
it says where each figure comes from ("Prévision d'un modèle Open-Meteo, pas un relevé.").

## Colors

All colors go through the custom properties of `:root` in `web/style.css`. Never write a hex value in a rule or in
markup when a variable exists.

| Token                | CSS variable     | Hex       | Role                                                                |
| -------------------- | ---------------- | --------- | ------------------------------------------------------------------- |
| `primary`            | `--nuit`         | `#111315` | Band background, primary buttons, country cards, 3px rules, links   |
| `primary-hover`      | `--nuit2`        | `#25292E` | Hover of dark surfaces, unselected controls on the band             |
| `accent`             | `--accent`       | `#FF4D4F` | Display numbers and names on dark, call button, marker hover        |
| `accent-text`        | `--accent-texte` | `#B3261E` | Red text on white (overlines). The accent itself fails on white     |
| `background`         | `--fond`         | `#FFFFFF` | Page background, selected controls on the band                      |
| `surface`            | `--voile`        | `#F0F1F3` | Tinted surface on white: pills, day cards, map placeholder, search  |
| `text`               | `--texte`        | `#111315` | Body text on white                                                  |
| `text-muted`         | `--gris`         | `#555B63` | Secondary text on white: notes, row details, footer                 |
| `text-on-dark-muted` | `--clair`        | `#D0D4D9` | Secondary text on the band, hover of the light button               |
| `border`             | `--trait`        | `#D3D6DA` | 1px row separators                                                  |

Contrast pairs to keep (WCAG AA for normal text is 4.5:1):

- `#FFFFFF` on `#111315`: 18.6:1. `#D0D4D9` on `#111315`: 12.5:1.
- `#FF4D4F` on `#111315`: 5.7:1. Red on dark is allowed at any size.
- `#111315` on `#FF4D4F`: 5.7:1. Text on the red panel is always near-black, never white (white gives 3.3:1).
- `#B3261E` on `#FFFFFF`: 6.5:1. `#555B63` on `#FFFFFF`: 6.9:1.
- `#FF4D4F` on `#FFFFFF`: 3.3:1. Never use the accent for text on white: use `accent-text`.

### Piste colors

The colors of piste difficulty are data, not brand. They follow the European convention and appear only as a 12px
dot (`.point`) next to a label, as the segments of the piste share bar (`.shares`), and on the map tiles. The dots
and the segments take them from the same rules of `web/style.css`, `.point.<kind>` and `.shares .<kind>`.

| Token                | Hex       | Label     |
| -------------------- | --------- | --------- |
| `piste-novice`       | `#1E8E4A` | Vertes    |
| `piste-easy`         | `#1D6FE0` | Bleues    |
| `piste-intermediate` | `#D4322A` | Rouges    |
| `piste-advanced`     | `#111111` | Noires    |
| `piste-other`        | `#B45309` | Autres    |
| `lift`               | `#4A5D78` | Remontées |

A dot is never the only signal: the label always sits next to it. Do not reuse these colors for states, charts or
decoration. The piste share bar is the one chart that carries them, because it shows piste difficulty and nothing
else.

On white the five colors stand out by themselves: from 4.2:1 (`piste-novice`) to 18.9:1 (`piste-advanced`). On the
dark grounds `piste-advanced` is the ground itself (1.0:1 on `#111315`, 1.3:1 on `#25292E`): there it needs the
white edge the share bar gives every segment.

There are no success, warning or error colors. A failed load is said in words, in the place where the content would
be ("Prévisions indisponibles", "Carte indisponible."), in `text-muted` or `text-on-dark-muted`.

There is one theme. The dark band and the white page are two parts of the same page, not a light and a dark mode.

## Typography

Two families, served by the site as WOFF2 files (`assets/fonts/`), loaded with `font-display: swap`:

- **Bricolage Grotesque** (600, 800): every heading, number and name. Stack `--titre`:
  `'Bricolage Grotesque','DM Sans',system-ui,sans-serif`.
- **DM Sans** (400, 500, 700): body, controls, notes. Stack: `'DM Sans',system-ui,sans-serif`.

No monospace family, no italics, and no weight outside the five loaded.

Display sizes are fluid. The token holds the maximum; the CSS uses `clamp()`:

| Token            | Class               | Size                         | Weight | Line height | Tracking |
| ---------------- | ------------------- | ---------------------------- | ------ | ----------- | -------- |
| `display-figure` | `.geant`            | `clamp(110px, 21vw, 300px)`  | 800    | 0.82        | -0.05em  |
| `display`        | `.mot`              | `clamp(56px, 11vw, 160px)`   | 800    | 0.9         | -0.05em  |
| `headline-lg`    | `.grand`            | `clamp(40px, 6vw, 80px)`     | 800    | 0.95        | -0.04em  |
| `headline-md`    | `.moyen`            | `clamp(28px, 3.4vw, 44px)`   | 800    | 1           | -0.03em  |
| `headline-sm`    | `.atouts h3`        | `28px`                       | 800    | 1.1         | -0.02em  |
| `lead`           | `.accroche`         | `clamp(30px, 3.4vw, 44px)`   | 600    | 1.5         | -0.01em  |
| `row-title`      | `.liste .nom`       | `clamp(26px, 3.2vw, 42px)`   | 600    | 1.1         | -0.02em  |
| `stat`           | `.chiffres b`       | `clamp(44px, 6vw, 64px)`     | 800    | 1           | 0        |
| `body-lg`        | band intro          | `20px`                       | 400    | 1.5         | 0        |
| `body`           | `body`              | `17px`                       | 400    | 1.5         | 0        |
| `label`          | `.bouton`, toggles  | `17px`                       | 700    | 1.5         | 0        |
| `caption`        | `.note`             | `14px`                       | 400    | 1.5         | 0        |
| `overline`       | `.surtitre`         | `14px`, uppercase            | 700    | 1.5         | 0.08em   |

Rules:

- **Weights have meaning.** 800 is for numbers and section headings. 600 is for names and sentences set in the
  heading family (station names, the lead, the day). 700 in DM Sans is for controls. 500 is for a label inside a row.
  400 is for reading.
- **Tracking tightens with size.** -0.05em from 110px, -0.04em around 80px, -0.03em around 44px, -0.02em around
  28px to 42px, and 0 for 24px and below. Only the uppercase overline has positive tracking.
- **Line height tightens with size.** Under 1 for display text, 1 to 1.1 for headings, 1.5 for body.
- **Minimum size is 14px.** Body is 17px, not 16px.
- **Numbers keep their unit.** Write "42 cm", "+12 cm", "35 km/h", with a non-wrapping line (`white-space:nowrap`)
  and the number formatting of the language of the page ("1 850", "1,850", "1850": the rules of `Intl` for `fr-FR`,
  `en-GB` and `es-ES`, written by `crates/ubac-web/src/format.rs`). In the giant figure, the unit is a `<small>` at 0.28em in
  white.
- Long words may break (`overflow-wrap:anywhere` on `.mot`) and multi-line leads are balanced (`text-wrap:balance`).

## Layout

- **Container**: `.page`, `max-width:1240px`, centered, with 24px side padding. The band is full-bleed and holds a
  `.page` inside.
- **Section rhythm**: each section of `main` is a `.bloc` with `padding-top:88px`. The footer has 72px above and 56px
  below. The band ends with 56px.
- **Spacing scale**: 4, 8, 12, 16, 24, 32, 40, 56, 88px. Gaps inside a component use 4 to 16px, between parts of a
  section 24 to 40px, between columns 48 to 64px.
- **No grid system.** Layout is flexbox with `flex-wrap` and a `flex-basis` that decides when a line breaks
  (`flex:1 1 380px` for a column of `.duo`, `flex:1 1 300px` for a station name). Card groups use
  `grid-template-columns:repeat(auto-fit,minmax(260px,1fr))`.
- **Section header**: `.entete` puts the heading on the left and a short paragraph (max 380px) or a button on the
  right, aligned on the baseline (`align-items:end`), with 24px below.
- **Touch targets**: 44px minimum for links in the band (`line-height:44px`), 48 to 52px for buttons and filters,
  76px for day tabs.
- **Horizontal scroll, not wrapping**, for the day tabs (`.onglets`, 120px minimum per tab) and for the forecast
  table when its columns do not fit (`.tableau`): `overflow-x:auto`.

There is one breakpoint, `max-width:700px`. Under it, a station row keeps the name and the snow height on the first
line and moves the details to a second line, and the forecast table becomes one card per day.
Everything else adapts through `clamp()` and wrapping.

## Elevation & Depth

The interface is flat. Depth is expressed by tone, in three steps:

1. **Page**: white `#FFFFFF`.
2. **Tinted surface**: `#F0F1F3` on white, `#25292E` on the band. Used for pills, cards and unselected controls.
3. **Inverted surface**: `#111315` on white, `#FFFFFF` on the band. Used for the selected control, the primary
   button, and a day with snow in the forecast table.

Selection is always an inversion of the ground, never a border or a shadow.

The only shadow is on a map marker (`.marque`): `box-shadow:0 2px 8px #0006` with a 2px white border, because the
marker sits on map tiles of unknown color and must stay legible.

Lines are used as structure, not as boxes: a 3px `#111315` rule opens a list or a column, and 1px `#D3D6DA` rules
separate rows.

There is no z-index scale, no sticky header, no modal, no toast and no tooltip. The map library manages its own
popups.

## Shapes

Corners are large and there are only four values:

| Token  | Value  | Used for                                                                       |
| ------ | ------ | ------------------------------------------------------------------------------ |
| `md`   | `16px` | Day tabs in the band, forecast table and its day cards                         |
| `lg`   | `20px` | Kept in the scale; no component uses it today                                  |
| `xl`   | `28px` | Large blocks: map, country cards                                               |
| `full` | `99px` | Everything pill-shaped: buttons, filters, search, markers, the piste share bar |

The radius grows with the size of the block. Anything that is clicked and fits on one line is a pill. Lists and rows
have no radius at all: they are ruled lines on the page. The piste dot is a 12px circle.

Icons are line drawings in one style, the one of the 18px search glyph: 2px stroke, round caps and joins, no fill
(see "Icons"). Arrows are text characters ("←", "→").

## Components

Every interactive element shows the same focus ring: `outline:3px solid #111315; outline-offset:3px`, and
`#FF4D4F` instead of `#111315` inside the band. Nothing is ever disabled: a control that cannot work is hidden
(`hidden`), and a list that is empty says so in a sentence.

### Band (`.bandeau`)

The dark header of each page. Background `#111315`, text `#FFFFFF`, notes and secondary paragraphs `#D0D4D9`. It
holds, in order: the navigation, an optional back link or country selector, the `h1`, then the answer of the page
(giant figure, key figures, day tabs). On a station page the `h1` is followed by the line that says where the resort
is (see "Place line"), then the key figures of the ski domain (see "Resort key figures"), and the dark card of the day
sits next to them.

### Place line (`.lieu`)

On a station page, right under the name: the `region` icon, the country, a middle dot, then the region, both in the
language of the page ("France · Savoie", "Spain · Aragon"). 16px 600 `#D0D4D9`, the region in white; `margin-top:-8px`
keeps the line close to the name. The region is a link to its group on the page of the country
(`/fr/country/fr#region-fr-73`, see "Region groups"). A station without a region names its country alone, with no
dot. The names are those of `data/regions-{fr,en,es}.json` and of the country names of `ubac-core`, never typed in
the template.

### Navigation (`nav`)

A wrapping flex row, `gap:8px 32px`, `padding:20px 0`. The logo is the mountain mark
(`assets/logo/ubac-dark.svg`, 32px, decorative: empty `alt`) followed 10px further by the word "ubac", lowercase,
Bricolage Grotesque 800 26px. It links to the home page and pushes the links to the right (`margin-right:auto`). Links are white, without underline, 44px tall. The current
page (`aria-current`) is weight 700 with an underline offset by 6px. There is no hamburger menu: links wrap.

### Buttons (`.bouton`)

- **Primary**: `#111315` background, white text, DM Sans 700 17px, 52px tall, `padding:0 24px`, pill, no border.
  Hover: `#25292E`.
- **Light** (`.bouton.clair`), for the band: white background, `#111315` text. Hover: `#D0D4D9`.
- A button that toggles (the 3D view, the satellite imagery) keeps the same look, sets `aria-pressed` and changes
  its label ("Vue 3D", "Vue à plat"; "Vue satellite", "Vue plan"). Two toggles of one section sit side by side in
  `.actions`. The satellite toggle is `hidden` when the map has no imagery.
- The basemap toggle (`#basemap`) is one of them, on the three maps: the `layers` icon, then "Fond hiver" while the
  default basemap shows and "Fond classique" while the Winter one does. It is `hidden` until the script of the map
  runs. See [Basemap choice](#basemap-choice).

One primary action per section at most. There is no secondary, ghost or destructive button.

### Toggles on the band (`.filtres a`, `.selecteur a`, `.onglets a`)

Every toggle is a link to the page of its view, written by the server: it works without a script. Unselected:
`#25292E` background, white text. Selected (`aria-current`): white background, `#111315` text. No hover color
change.

- Measure toggle (`.filtres`, on the map of every station) and country selector (`.selecteur`, on a country page):
  pill, 700, 48 to 52px tall, `padding:0 20px`, `gap:8px`.
- Day tabs (on the map of every station): 16px radius, 76px tall, `padding:14px 16px`, left-aligned, two lines: the
  day in 14px, the selected measure in Bricolage Grotesque 800 24px.

### Search field (`.recherche`)

A pill 52px tall, max 460px wide, with the search glyph, a visually hidden `<label>` (`.cache`) and a borderless
input. Background `#F0F1F3` on white, `#FFFFFF` on the band. Text `#111315`. The result count is announced below in
a `.note` with `role="status"`.

### Station list (`.liste`)

An ordered list that opens with a 3px `#111315` rule; each row closes with a 1px `#D3D6DA` rule. The whole row is one
link with `padding:18px 0`, in four parts: country code (44px, `#555B63`, 500), name (`row-title`), details
(`#555B63`), selected measure (Bricolage Grotesque 800, right-aligned, min 150px). The list is sorted by that
measure, and the other one opens the details. Hover underlines the name only, 3px
thick, offset 6px. The row has no background, no radius and no chevron.

### Pills (`.pilules`)

Non-interactive labels: `#F0F1F3` background (`#25292E` on the band), pill radius, `padding:8px 16px`, `gap:8px`. A
pill may start with a piste dot. Pills are facts (a legend), never filters. The band of a station page has no pill:
its facts are the key figures of the ski domain.

### Key figures (`.chiffres`)

On the band, a row of figures with `gap:24px 64px`: the value in `stat` white, the legend below in `#D0D4D9`.
Three figures at most.

### Resort key figures (`.reperes`)

On a station page, under the name of the resort and in place of the pills of the first version: the size of the ski
domain in four figures, in this order: the altitude of the bottom of the pistes ("1 353 m"), the altitude of their
top ("2 455 m"), the kilometres of pistes ("30 km") and the number of lifts ("12").

- **Markup**: a `<dl>`; each figure is a `<div>` with its legend as `<dt>` and its value as `<dd>`. The value is
  drawn above the legend (`flex-direction:column-reverse`), and a screen reader hears the legend first.
- **Figure**: Bricolage Grotesque 800, `clamp(30px,3.6vw,44px)`, line height 1, tracking -0.03em, white, on one
  line, with its unit ("m", "km"; the lifts are a bare count). No figure is red: the name above and the fresh snow
  of the card next to it already are, and the band keeps one thing to read first.
- **Legend**: 13px `#D0D4D9`, after its icon (18px): `bas` "Bas des pistes", `sommet` "Haut des pistes", `piste`
  "Pistes", `remontee` "Remontées" ("Remontée" for one lift).
- **Layout**: a grid of four columns as wide as their content, `gap:20px 36px`, aligned on the left. Under 700px,
  two columns of equal width, `gap:20px 24px`: the two altitudes on the first line, the pistes and the lifts on
  the second.
- **Source**: the server writes the strip from the domain file of the station (`bottom_m`, `top_m`, `lifts` and the
  kilometres of `km`, see the README), so it is in the page when it arrives and never fills in later. Nothing is
  typed by hand in `data/stations.json`.
- **A missing figure is left out**, with its legend and its icon, and the others close the gap: never "0", never a
  dash. Pistes that do not round to a kilometre are left out too. A station without any figure has no strip.

One line under the strip, a `.note`, gives the altitudes of the forecast: "Prévisions en haut (2 455 m) et en bas
(1 353 m) des pistes", the two altitudes of the strip. A station forecast at one altitude says "Prévisions vers
1 800 m" instead: the strip may show two altitudes, and the forecast of the card is then for a third one.

### Giant figure (`.geant`)

The figure of the selected day and measure, in `display-figure`, `#FF4D4F`, with the unit in white. It is
`aria-hidden`: the sentence next to it (`.resume`, `role="status"`) says the same thing in words. Fresh snow keeps
its sign ("+17 cm"), snow on the ground has none ("34 cm").

On the home page the figure is the fresh snow of today where it falls most, and the deepest snow on the ground when
no fall is expected. The sentence names the station and links to it.

### One measure at a time

A country page shows today only, with no card of the day, no measure toggle and no day tabs (issue #137). The ribbon,
the order and the large figure of its cards and its map markers show the fresh snow of today; the key figures of its
band and the other figures of its cards are of today too.

The map of every station shows one measure, fresh snow or snow on the ground, chosen with the measure toggle
(`.filtres`) above the day tabs. The measure and the day drive every figure of that page together: the day tabs, the
order and the figures of the station list, and the markers. Never show a figure that follows another day or another
measure than the one selected. The sentence under each section heading says which measure and day it shows.

### Loading

The server writes the whole page (`crates/ubac-web/src/pages.rs`, templates in `web/`): names, figures, dates, sentences and lists
are in the HTML it sends. Nothing of the forecast loads later, and a heading never shows a placeholder.

When a whole forecast is missing, the figures of the band show an en dash ("– cm") with their legend, next to the
sentence that says so. On a station page that has its forecast, a single measure Open-Meteo did not give is left
out: its tile, its cell or its whole column is absent, and the page never shows a dash or a zero in its place. Only
the map of a station fills in the browser: it holds a sentence until then, and has a `min-height`, so that nothing
moves when the data lands. The key figures of the ski domain, the piste share bar and the ski area table are not
loaded: the server writes them from the figures of the catalogue.

### Country cards (`.pays-cartes`)

Cards 220px tall minimum, 28px radius, `padding:28px`, in an auto-fit grid of 260px columns with 16px gaps. An active
card is a link: `#111315` background, country name in `#FF4D4F` (800, `clamp(36px,4vw,56px)`), a line of figures in
white, and a 700 call to action pinned to the bottom ("Voir le bulletin →"). Hover: `#25292E`. A card that is not
available yet (`.bientot`) is `#F0F1F3` with `#555B63` text and is not a link.

### Region groups (`.region`)

A country page lists its stations by region: one `<section class="region">` per region, with the region code as its
`id` (`region-ch-vs`), so a region can be linked to. The heading is an `<h3 class="moyen">` that opens with a 3px
`#111315` rule and `padding:16px 0 24px`: the `region` icon at 22px, the name of the region in the language of the
page, and the number of its stations in 14px 700 `#555B63`. The cards of the region follow, in their grid, and 40px
separate two regions.

- **Order**: the regions in the alphabetical order of their name in the language of the page, whatever the case
  and the accents ("Ávila" between "Aragón" and "Barcelona"). A station without a region is in a last group,
  "Autres stations". Inside a region, the cards keep the order of the page: the fresh snow of today.
- **Names**: from the Unicode CLDR, without the word that opens some of them ("Berne", not "canton de Berne").
- **Search**: a region whose every card the search hides is hidden too.
- The station name in a card is an `<h4>`, under the `<h3>` of its region, in the same style as before.

### Feature columns (`.atouts`)

Columns of 260px minimum with `gap:32px 48px`. Each opens with a 3px `#111315` rule, 20px of padding, a `headline-sm`
and a paragraph in `#555B63`. No card, no icon.

### Two columns (`.duo`)

Two flex columns of 380px minimum, `gap:32px 56px`; `.large` takes 1.4 of the width. Inside a column, elements stack
with `gap:18px`. An optional overline (`.surtitre`) in `#B3261E` sits above a heading.

### Ski area table (`.domaine`)

Same ruled-list language as the station list: piste dot, label (500), length in Bricolage Grotesque 800 22px,
`padding:14px 0`.

The server writes the table from the kilometres of the catalogue, in the order green, blue, red, black, other, then
the lifts, each length with one decimal in the language of the page ("12,8 km", "12.8 km"). A category under
0.05 km, which would read "0 km", is left out, as in the bar. A domain without a way says so in one row ("Aucune
piste trouvée dans OpenSkiData."). The script of the page adds nothing to the table: it draws the ways on the map
and shows the link to the official piste maps.

### Resort photo (`.photo`)

In the "La station." column, above the text of the Wikipedia article (issue #128): the page image of that same
article, so the photo and the text always match. A `<figure>`: the image, then its credit in a `<figcaption
class="note">`.

- **Image**: the thumbnail of Commons at 500 px, one of the widths Wikimedia serves, with its `width` and `height`
  attributes, so its place is kept before it loads, and `loading="lazy"`. It fills the width of its column
  (`height:auto`), 12px radius, on a `#D3D6DA` ground while it loads. A tall photo is cut to 420px
  (`object-fit:cover`), never stretched.
- **Text alternative**: the `alt` names the article in the language of the page ("Image de l’article Wikipédia
  « Gourette »"): the server knows what article the photo illustrates, not what it shows.
- **Credit**: the `photo` icon, then "Photo :", the author, the licence linked to its deed, and "Wikimedia Commons"
  linked to the page of the file ("Photo : Myrabella, CC BY-SA 3.0, Wikimedia Commons"). A photo in the public domain
  or under CC0 may have no author; the public domain is named in the language of the page and has no link.
- **No photo** when the article has none, or when its licence is not CC BY, CC BY-SA, CC0 or the public domain: the
  column is then as before, the text alone. Nothing takes the place of a missing photo.

### Nearby resorts (`.voisines`)

At the end of the "La station." column: an `<h3 class="voisines-titre">` (18px 800, the `voisines` icon, "Stations
voisines"), then the five nearest resorts in the ruled-list language of the ski area table: the name of each, a link
to its page in the language of the page (500), and its distance in 800 on the right ("17,7 km", "17.7 km"), nearer
first. A `.note` follows: the distances are as the crow flies ("Distances à vol d’oiseau."), then, only when the list
leaves out parts of the ski area of the resort, their names ("Du même domaine skiable, hors de la liste :
GrandValira."). A page whose list leaves nothing out never says that it does.

- **Distance**: great-circle distance between the coordinates of the two resorts, with one decimal in the format of
  the language, the decimal left out when it is zero ("8 km"), as in the ski area table.
- **Left out**: the resort itself, and the parts of its own ski area: two resorts whose ski areas share a source of
  OpenSkiData (`ski_area` or `other_sources`), as Canaro and GrandValira. The rule takes the resorts two by two:
  Les Trois Vallées shares a source with Méribel only, so Val Thorens and Les Menuires stay in its list. Borders do
  not count: Formigal is near Gourette.

### Piste share bar (`.shares`)

A stacked horizontal bar above the ski area table: one segment per piste color, as wide as its share of the
kilometres of pistes, in the order green, blue, red, black, other. Lifts are not pistes and have no segment. A
color that the table leaves out (less than 0.05 km, which would read "0 km") has no segment either, and a domain
without a piste has no bar. The bar answers "mostly blue or mostly red?" at a glance; the table under it keeps the
names and the figures.

- 16px tall, the full width of its column, `99px` radius, no label on the segments.
- The server writes it as an inline `<svg class="shares" role="img">` with one `<rect>` per color. The start and the
  width of a segment are the `x` and `width` attributes, in percent with one decimal: the Content-Security-Policy
  refuses a `style` attribute, and no script is needed. The fill comes from the class of the segment.
- The shares are tenths of a percent that add up to exactly 100 %.
- Every segment has a 2px white stroke. On white it separates two neighbours (green next to red when a resort has
  no blue piste); on a dark ground it would keep black apart from the ground.
- Color is never the only signal: the `aria-label` of the bar names every color with its share ("Part de chaque
  couleur dans les kilomètres de pistes : Vertes 15,2 %, Bleues 33,6 %, Rouges 43,4 %, Noires 7,8 %."), each
  segment holds the same words in a `<title>`, and the table under the bar pairs every dot with its label and its
  length.
- A share too small to draw (under about 1 % of the bar) is only a gap: the bar is not stretched to show it.

### Icons (`.icone`)

A station page draws one icon per measure and per sky, to make the forecast readable at a glance. The drawings are
the `<symbol>` elements of `web/icons.html`, written once at the top of the page and drawn with
`<svg class="icone" aria-hidden="true"><use href="#i-<name>"/></svg>`: no icon font, no library, no file from
another site.

| Name                                                        | Stands for                                                                  |
| ----------------------------------------------------------- | --------------------------------------------------------------------------- |
| `soleil`, `nuages`, `brouillard`, `pluie`, `neige`, `orage` | The sky, in the six words of the weather codes                              |
| `thermometre`, `chaud`, `froid`                             | Temperature now, maximum, minimum                                           |
| `flocon`, `sol`                                             | Fresh snow, snow on the ground                                              |
| `vent`, `rafales`                                           | Wind, gusts and the "Vent fort" mark                                        |
| `isotherme`                                                 | Altitude of the 0 °C level                                                  |
| `bas`, `sommet`                                             | Bottom and top of the pistes                                                |
| `piste`, `remontee`                                         | Kilometres of pistes, number of lifts                                       |
| `langue`                                                    | The language switch of the footer (a globe)                                 |
| `carte`                                                     | The link to the map of every station                                        |
| `position`                                                  | The "Près de moi" button of that map                                        |
| `region`                                                    | A region heading of a country page, the place line of a resort page (a pin) |
| `photo`                                                     | The credit of the photo of a resort page                                    |
| `voisines`                                                  | The heading of the nearby resorts of that page                              |
| `fermer`                                                    | The button that closes the card of a station                                |
| `relief`                                                    | The 3D view button of that map                                              |
| `layers`                                                    | The basemap toggle of every map                                             |
| `avalanche`                                                 | The avalanche danger level of a resort page                                 |

- **One style**: 24px grid, `fill:none`, `stroke:currentColor`, 2px stroke, round caps and joins. An icon takes the
  color of the text next to it, so it works on white, on the band and on a dark row without a rule of its own.
- **Sizes**: 18px in a tile legend, in the legend of a key figure and above a column header, 26px for the sky of a day in the table, 22px in the heading of a region, 14px in the
  "Vent fort" mark and in front of a figure of one end of the pistes (16px in the key of the ends and in a tile), 0.62em before the figure of the week snow headline (the only icon in `#B3261E`).
- **Always with its words.** Every icon is `aria-hidden` and sits next to the label or the value it illustrates
  ("Nuages", "Rafales"). An icon is never the only signal, and a control is never an icon alone: a link or a
  button that has a symbol shows it in front of its words ("Carte des stations", "Près de moi", "Fermer").
- **Where**: the key figures of the ski domain, the tiles of the dark card, the column headers of the forecast table, the sky cell of each day, the figures of the bottom and of the top of the pistes
  (`bas`, `sommet`) and their key, the snow headline, the strong-wind mark, and the language switch of the footer of every page. The link to the map of every station carries `carte` wherever it stands
  (navigation, home page, country page). On that map, the measure toggle, the markers, the legend and the cards of the list carry the icon of their measure. The basemap toggle of every map carries
  `layers`. The heading of each region of a country page carries `region`, and so does the place line of a resort
  page. The credit of the photo of a resort page carries `photo`, and the heading of its nearby resorts `voisines`.
  The home page and the country pages have no other icon yet.

### Avalanche danger (`.danger`)

At the end of the week of a resort page, the avalanche danger level of the day in the area of the resort (issue #124):
the `avalanche` icon and "Risque d’avalanche", a swatch (`.pastille`), the number of the level and its word
("3 Marqué"), then a note with the name of the area, the validity of the bulletin and the credit of its service, and the
sentence that asks to read the full bulletin before going off-piste.

| Class         | Fill                                                           | Level              |
| ------------- | -------------------------------------------------------------- | ------------------ |
| `danger-1`    | `#CCFF66`                                                      | 1, low             |
| `danger-2`    | `#FFFF00`                                                      | 2, moderate        |
| `danger-3`    | `#FF9900`                                                      | 3, considerable    |
| `danger-4`    | `#FF0000`                                                      | 4, high            |
| `danger-5`    | red `#C00000` and black chequer                                | 5, very high       |
| `danger-none` | none, dashed border in `--gris`                                | not rated          |

- **The official colours.** The fills are the "Colors" of the European danger scale, read on the downloads page of
  EAWS (avalanches.org) on 2026-12-23, and the chequer of level 5 is the pattern of its scale. They are the only
  colours of the site that are not its own.
- **Next to the words, never behind them.** The swatch is a 20px square with a 1px border, before the number and the
  word: yellow is never a ground for text, and the colour is never the only signal. The swatch is `aria-hidden`.
- **Not rated is not level 1.** An area its service does not rate has an empty swatch and no number.

### Current conditions (`.tuiles.calme`)

On a station page, the dark card of the band holds two groups of tiles (`.tuiles`), each under its overline: "Bulletin
du jour" (snow on the ground, fresh snow of the day, strongest gust of the day) and "En ce moment" (temperature, sky of
the day, gusts, 0 °C level of the hour). The card agrees with the first row of the week (issue #125):

- **Strongest gust** ("Rafale maximale"): the figure of the gusts column on the same day, never the strongest wind,
  which calls calm a day of 75 km/h gusts. When the gusts go above 60 km/h the tile carries the "Vent fort" mark of
  the table under its figure: see "Strong wind".
- **Fresh snow**: the figure in `#FF4D4F` when it rounds above zero. The server sets the class `.accent` on its `<b>`,
  never on a "+0 cm", which keeps the white of the other figures: a red zero draws the eye to a figure that says
  nothing. No rule colours a tile by its position.
- **0 °C level**: one figure, see "Bottom and top of the pistes".

The second group has the modifier `.calme` and no red figure, so the card keeps one figure to read first at most. A
measure Open-Meteo did not give has no tile, and a forecast without current conditions has no second group. The card
ends with the note that says this is a model forecast, not a reading, and when it was fetched: see "Notes and footer".

### Bottom and top of the pistes (`.ends`, `.pair`, `.upper`, `.lower`)

A station whose domain file gives the bottom and the top of its pistes, more than 400 m apart
(`MIN_ALTITUDE_SPAN_M` in `crates/ubac-forecast/src/altitudes.rs`), is forecast at both. The page then shows two figures
per measure, and the top is always the one to read first. A station forecast at one altitude, its reference altitude,
has none of what follows and looks as it did.

- **Key** (`.ends`): the two ends with their altitudes, the top first: the `sommet` icon, "Haut des pistes" and
  "2 455 m" in bold, then the `bas` icon, "Bas des pistes" and "1 353 m". 13px, in a line that wraps. It stands in
  the dark card under "Bulletin du jour" (`#D0D4D9`, altitudes in white) and ends the `<caption>` of each forecast
  table (`#111315`, under the dates; one end per line on a phone).
- **Tile** (`.pair`): the figure of the top in the size of the tile, after the `sommet` icon (16px, `#D0D4D9`), and
  beside it the figure of the bottom, 14px 700 `#D0D4D9`, after the `bas` icon (14px). The pair wraps: on a narrow
  tile the bottom goes under the top. The tile keeps its legend and its icon, and the fresh snow that falls stays the
  red one.
- **Table cell**: the top on the first line (`.upper`), after the `sommet` icon (14px `#555B63`), and the bottom
  under it (`.lower`, 13px 400 `#555B63`), after the `bas` icon. Both ends share the column of their measure: the
  table keeps its seven columns and does not get wider. In the sky column each end has the icon of its own sky,
  26px for the top and 18px for the bottom. On a dark row the bottom and the end icons are `#D0D4D9`. On a phone the
  two figures stay on the line of their measure, the top then the bottom, and wrap when the line is full.
- **Words, not icons alone**: each figure of one end is followed by its altitude in words for a screen reader
  ("à 2 455 m", off screen with `.cache`); the icons are `aria-hidden`, as everywhere.
- **Only what differs is shown twice.** A column shows both ends when its measure reads differently at the bottom on
  at least one day of the table. A measure that reads the same at both ends on every day keeps one figure per day,
  without an end icon, and a `.note` under the table names it: "Même prévision en haut et en bas des pistes : Ciel,
  Vent." A tile whose two figures read the same shows one, for both ends. A measure one end lacks shows the figure of
  the other, with its icon.
- **One 0 °C level**: it is one altitude of the air, and the two locations give two of them, as two grid cells do
  (2 220 m and 1 760 m at noon on 23 December at Val Thorens). Two figures read as a contradiction, so the tile of the
  moment and the column of the tables give the one of the query of the top, once and without an end icon, and the
  note never names it (issue #125). Without a figure at the top there is none: the bottom does not stand in for it.
- **What is said of the week is said of the top**: the week snow headline and every clause of its sentence, the dark
  row of a day with snow, the "Vent fort" mark and the 0 °C level read the forecast of the top; the note under the
  week names the headline, as "Le résumé de la semaine", and the mark.

In the answer recorded on 2026-12-17 every measure differs between the two ends, the wind and the 0 °C level
included: Open-Meteo picks the grid cell of a location with its elevation, so the two ends of one point are two
cells. The six columns of the measures read at each end therefore show both ends, the 0 °C level shows the top
alone, and the "same forecast" note is for the day they stop differing.

### Week snow headline (`.cumul`)

Opens "La semaine.": the total of new snow over the first seven days as a very large figure (Bricolage Grotesque 800,
`clamp(56px,9vw,104px)`, `#111315`, on its own line), then the sentence that finishes it in 18px `#555B63`: "132 cm
en 7 jours, dont 47 cm lundi." The peak day is named by its weekday. When no snow is expected there is no figure,
only the sentence "Aucune chute de neige prévue sur 7 jours.": never "0 cm". The count of days is the number of days
that have a snowfall figure.

The sentence of the week then says what else the tables under it hold, one short sentence per kind, in this order
(issue #126). Each one reads the days as the table does, so the sentence never says what a row contradicts:

- **Strong wind**, from the days of the week alone: the days the gusts column marks "Vent fort" (above 60 km/h,
  `STRONG_GUST_KMH`), with the strongest of their gusts rounded as that column writes it. "Vent fort en altitude
  mercredi, jeudi et vendredi (rafales jusqu’à 107 km/h)." Up to three days are named; more are counted, "Vent fort
  en altitude sur 6 jours (rafales jusqu’à 93 km/h).", since naming three of them would call the others calm.
- **Clear sky**, from the days of the week alone: the days of weather code 0 (`CLEAR_SKY_CODE` in
  `crates/ubac-web/src/format.rs`), the rows the table writes "Soleil". "Grand beau samedi et dimanche." Up to two
  days are named; more are counted, "Grand beau sur 3 jours." Code 1, "Mainly clear", is left out: the table writes
  it "Nuages".
- **Coming snow**, from the days after the week alone: the first of them the later table sets apart as a day with
  snow (from 0.5 cm, `SNOWY_DAY_CM` in `crates/ubac-web/src/forecast.rs`), named by its weekday and its day of the
  month, since the later days take again the weekdays of the week, and always as a trend: "Neige à partir du
  mercredi 30, en tendance."

A kind with nothing to say is left out: a week with snow and nothing else reads as above. Without any snowfall figure
the other sentences stand alone, without a figure; with nothing to say at all the headline is absent. In Spanish
each weekday of a list takes its article ("el jueves y el viernes"); the lists of the three languages join their last
item as `Intl.ListFormat` does (Node.js 26: "a, b et c", "a, b and c", "a, b y c").

### Forecast table (`.tableau`, `.previsions`)

The week of a station, and the days after it, as a real `<table>`: a `<caption>` that gives the dates ("Prévisions
jour par jour, du mer. 16 au mar. 22"), a header row of `<th scope="col">` (Jour, Ciel, Maxi, Mini, Neige fraîche,
Vent, Rafales, Isotherme 0 °C) and one row per day that opens with a `<th scope="row">` ("jeu. 17").
Every element carries its ARIA table role, because the phone layout changes their `display`.

The snow on the ground has no column: past today the modelled depth jumps where Open-Meteo changes model, without
any snowfall (issue #122, explained in `docs/explanation/forecasts.md`). The tile "Neige au sol" of the dark card
shows the one of today.

- **Desktop**: a white block with a 16px radius and a 1px `#D3D6DA` border (`.tableau`, which scrolls sideways when
  the columns do not fit). Rows are ruled lines, 1px `#D3D6DA`. Figures are right-aligned, 15px, weight 500, on one
  line; the day is left-aligned in 700; column headers are 12px 700 `#555B63`.
- **Phone** (under 700px, CSS only): each row is a card (white, 16px radius, `padding:16px 20px`, 12px apart). The
  day is its title (18px, 800). Each cell is a line: the column header, written from `data-label` in `#555B63`, then
  the value on the right. The header row is moved off screen, still read by assistive technology.
- **A day with snow** (at least 0.5 cm, `.neige`) inverts its ground: `#111315` with white text, as a row and as a
  card.
- **A missing measure** leaves its cell empty; on a phone the empty line is not shown. A measure that no day of the
  table holds has no column.

The 0 °C level of a day is the value at noon; the note under the table says so. For a station forecast at both
ends of its pistes it is the one of the top, and the caption ends with the key of the two ends and a cell may hold two
figures: see "Bottom and top of the pistes".

### Strong wind (`.alerte`)

A day whose gusts go above 60 km/h (`STRONG_GUST_KMH` in `crates/ubac-web/src/forecast.rs`) carries the words "Vent
fort" under its gusts: 12px uppercase 700, `#B3261E` on white and `#FF4D4F` on a dark row. The tile of the
strongest gust in the dark card carries the same mark under its figure on such a day, read at the top as in the
table, in `#FF4D4F` (`.tuiles .alerte`). The words are the signal; the red only repeats them. When a day is marked,
one sentence under the table says what it means: "Vent fort :
rafales de plus de 60 km/h. Les remontées du haut du domaine peuvent s’arrêter." The mark opens with the `rafales`
icon. There is no warning color.

### Later days (`.apres`)

Days 8 to 14 sit in a `<details>` under the week, closed on load, with no script. Its `<summary>` is 700, 48px tall,
and says what is inside and how much to trust it: "Jours 8 à 14, moins certains". Open, it shows a second forecast
table and a note: beyond seven days the forecast is a trend that changes from one model run to the next.

### Map (`.carte`)

A MapLibre map in a block with a 28px radius, `height:min(70vh,560px)`, min 360px, `overflow:hidden`. Before loading
it is a `#F0F1F3` block with a centered sentence in `#555B63`. Station markers (`.marque`) are pills: `#111315`, white
800 15px text, 2px white border, shadow. Hover: `#FF4D4F` background with `#111315` text. A marker shows the selected
measure for the selected day.

The map of a resort page shows its relief flat, on the Carto basemap: a shading (shadows `#111315`, lit slopes white)
and contour lines in `#555B63`, one in five thicker and, from zoom 13, with its altitude in metres. They stay quieter
than the pistes, which are drawn above them, and the satellite imagery covers them.

### Full map (`.plein`, `/{lang}/map`)

One map of every station, whatever its country. The page is the map: a short band (`.bandeau.court`, no diagonal,
24px below) holds the navigation, the `h1` in `headline-md`, one sentence, the measure toggle and the day tabs, and
the map takes the rest of the first screen, full-bleed, without radius or border
(`height:max(420px,100dvh - band)`; the script measures the band into `--bande`). The list of the stations follows,
as the cards of a country page, each with its country in its overline. The map section is `hidden` in the HTML and
shown by the script: without JavaScript or WebGL the page is its controls and its list, and says so in one sentence
when the map fails.

The measure and the day are links, in the path (`/map`, `/map/ground`, `/map/fresh/2`). The
script keeps the place the map shows after the `#` of the address (`#map=zoom/lat/lon`) and adds it to those links
and to the language switch, so a view can be shared and another day opens on the same place.

**Markers.** A marker is a `<button class="marque">`: the icon of the measure, then the value with its sign and its
unit ("+12 cm"), written by the server. Its ground follows the value on one scale of four steps, which uses the
palette and no new colour: the more snow, the stronger the ground, and the accent is kept for the most.

| Level | Class       | Ground                          | Text      | Fresh snow of the day | Snow on the ground |
| ----- | ----------- | ------------------------------- | --------- | --------------------- | ------------------ |
| 0     | `.niveau-0` | `#FFFFFF`, 2px `#D3D6DA` border | `#111315` | 0 cm, or no figure    | 0 cm, or no figure |
| 1     | `.niveau-1` | `#D0D4D9`                       | `#111315` | 1 to 9 cm             | 1 to 49 cm         |
| 2     | `.niveau-2` | `#25292E`                       | `#FFFFFF` | 10 to 29 cm           | 50 to 99 cm        |
| 3     | `.niveau-3` | `#FF4D4F`                       | `#111315` | 30 cm and more        | 100 cm and more    |

The steps are `FRESH_STEPS` and `GROUND_STEPS` in `crates/ubac-web/src/pages/full_map.rs`, on the rounded figure the
marker shows. Contrast: 18.6:1, 12.5:1, 14.6:1 and 5.7:1. The colour is never the only signal: the number is on
every marker, a missing figure is an en dash ("– cm"), and the legend under the map (`.pilules`, a 12px `.point`
with a 1px `#555B63` border per level) writes the amounts of each level. Hover keeps the ground and turns the border
`#111315`. The markers of a country map keep their single dark ground.

**Groups.** At low zoom MapLibre groups nearby stations (a clustered GeoJSON source, 60px radius, up to zoom 9); each
group is drawn as a DOM marker too (`.marque.groupe`): the number of its stations in a `#111315` disc, then the
highest value among them, on the ground of that value. Its accessible name says both ("4 stations, jusqu’à +12 cm.
Zoomer sur ce groupe."). A click zooms to where the group splits.

**Card of a station (`.apercu`).** A click on a marker opens, over the bottom left of the map, a copy of the card of
the station from the list: name, country and altitude, the figures of the day and the link to its page, under a
"Fermer" button. It is a non-modal `role="dialog"` named by the station: it takes the focus when it opens, Escape, the
button or a click on the map closes it, and the focus goes back to the marker. On a phone it takes the width of the
map.

**Near me (`#near`).** A light button over the top left of the map, with the `position` icon. The browser is asked
for the position only on a click. The map then flies there and shows an accent dot with a white ring (`.ici`); a
refusal is one sentence next to the button. The page is the only one whose `Permissions-Policy` allows the
position, and only for the site itself.

**3D view (`#view`).** Next to it, the toggle of a station map: the `relief` icon, "Vue 3D" then "Vue à plat",
`aria-pressed`. It adds the terrain and tilts the camera to 60°; the markers follow the ground.

**Basemap (`#basemap`).** After the 3D view, the basemap toggle described below, as a light button.

These elements sit on map tiles of unknown colour, so they carry a shadow, as the markers do.

### Basemap choice

Every map (station page, country page, map of every station) has two basemaps: Carto Voyager, the default, and the
Winter style of [Maptoolkit](https://www.maptoolkit.org/). One toggle switches between them, written once in
`web/common.js`.

- **Button** (`#basemap`): a `.bouton` with the `layers` icon and its words, `aria-pressed="true"` while the Winter
  basemap shows. It names what a click gives: "Fond hiver", then "Fond classique". On a station page it is the first
  button of `.actions`; on a country page it stands under the map, before the link to the map of every station; on
  the map of every station it is a light button of `.outils`.
- **What stays**: the piste tiles, the markers and their groups, the satellite imagery, the 3D terrain and the
  camera are the same after a switch. The piste tiles are drawn over the pistes the Winter style draws itself, so
  the legend of the page holds on both basemaps.
- **Credit**: under Carto, the credit of MapLibre as it always was, which folds into a button on a narrow map. Under
  Maptoolkit, the credit never folds ("© Maptoolkit © Openstreetmap", with its two links, bottom right) and the
  Maptoolkit logo stands bottom left, 24px high, with a link to Maptoolkit. No control of the site may cover either.
  Both leave with the Winter basemap.
- **Memory**: the choice is kept in the local storage of the browser and applies to every map of the site.
- **Failure**: a Winter basemap that does not load leaves the default one, and one sentence says so in a `.note`
  with `role="status"` (`#basemap-status`): under the map, or next to the buttons on the map of every station.

### Notes and footer

`.note` is 14px `#555B63` (`#D0D4D9` on the band) and carries sources, limits and safety advice.

A note that names a source also dates it, in the same `.note` and in the language of the page: the date is one more
sentence after the source, never a block, a badge or an icon of its own. On a station page:

- **The forecast** is dated by its fetch from Open-Meteo, on the clock of the station: "Prévision récupérée le 17
  décembre à 10 h 05 (heure de la station)." ("Forecast fetched on 17 December at 10:05 (resort time).", "Previsión
  obtenida el 17 de diciembre, 10:05 (hora de la estación)."). The sentence follows the two notes that name
  Open-Meteo, the one that ends the dark card and the one under the week. Every forecast block of the page comes
  from one fetch, so the tiles of the moment, the tables and the later days do not repeat it. A forecast served from
  the cache keeps the time of its fetch: the page never shows the time it was written at.
- **The ski domain** is dated by its OpenSkiData dump, after its sources: "Export OpenSkiData du 16 décembre 2026
  (UTC)." The day is the one the dump was built, in UTC, and the note says so.
- **The Wikipedia summary** has no date: its note names the article, which holds its own history.

A date that is not known is left out and the source stays alone: no dash, no "unknown", and never the date of the
request in its place. The server writes every date; no script computes or localises one.

The footer is 14px
`#555B63`, three blocks pushed apart: the tagline, the data credits, which end with a link to the About page
(`/{lang}/about`), and the language switch.

### Language switch (`.langues`)

The last block of the footer of every page (`web/footer.html`): the globe icon (`langue`, 18px), then one link per
language, each written in its own language ("Français", "English", "Español") and never translated. A link leads to
the same page in that language, the same measure and day included. The links are those of `nav`: 14px, 44px tall,
`#D0D4D9`, white on hover. The current language is white, bold and underlined, and carries `aria-current="true"`:
it is not marked by a color alone. Each link has `lang` and `hreflang`, and the `<nav>` has an `aria-label` in the
language of the page ("Langue", "Language", "Idioma"). There is no flag: a flag is a country, not a language.

The band holds the same switch in short, before the call button of `nav` (`web/switch.html`): a `#25292E` pill
(99px radius, `ffffff1f` border) with the globe, then the codes "FR", "EN", "ES" in white 13px bold, the name of
each language in its `title`. The current one inverts the ground, white with `#111315` text, as the toggles of the
band do.
It is there to change language in one click from the top of any page; the footer keeps the full names.

### Links

Inline links are `#111315` with the default underline. Links inside components have no underline and show hover
through the component.

### Title and link preview (`web/head.html`)

What a search result, a browser tab or a shared link shows of a page, before the page itself.

- **Title of a station or a country page**: the place first, the brand last, after a middle dot, in 65 characters
  at most, so that a search result shows it whole: "Val Thorens : neige et météo en haut et en bas des pistes ·
  Ubac", "Espagne : bulletin neige des stations de ski · Ubac". A station whose name is too long drops the details
  one after the other: the altitudes, then the words, until "{name} · Ubac" is left. The home page, the About page
  and the map keep a title that opens with the brand: they are the site itself, not a place. A title is a key of the
  catalogue, as every text is.
- **Preview image**: `assets/logo/ubac-preview.png`, a PNG of 1200 × 630, the size a link preview asks for; a link
  preview refuses an SVG. It is the mark of `assets/logo/ubac-dark.svg`, white and `#FF4D4F`, centred on `#111315`,
  with no text, so it is the same in every language. There is no photo and no illustration, as on the pages.
  `make preview-image` writes it again from the logo (`hack/preview-image.sh`, which needs `rsvg-convert`). Every page
  names it in `og:image`, with its size and a text of the catalogue in `og:image:alt`, and asks for the large card
  (`twitter:card` `summary_large_image`).

## Do's and Don'ts

Do:

- Use the CSS variables of `:root` for every color, and add a variable before adding a color.
- Put the answer of the page in the band, in one number or one name set in `#FF4D4F`.
- Mark selection by inverting the ground: white on the band, `#111315` on white.
- Use `#B3261E` for red text on white, and `#111315` for text on red.
- End headings with a full stop and keep them to a few words.
- Write the unit after every number, and say where the figure comes from in a `.note`, with its date when it is
  known.
- Keep interactive elements at least 44px tall, with the 3px focus ring.
- Say failures in words where the content would be, and hide controls that cannot work.
- Pair every piste color with its label.

Don't:

- Don't add a second accent color, a gradient, or a success, warning or error color.
- Don't use `#FF4D4F` for text on white, or white text on `#FF4D4F`.
- Don't add shadows, borders around cards, or blur. The map marker is the only shadow.
- Don't add photos, illustrations, emoji or an icon library: an icon is a `<symbol>` of `web/icons.html`, in the
  one line style, next to its words.
- Don't use a radius other than 16, 20, 28 or 99px, and don't round list rows.
- Don't set body text under 14px or headings in DM Sans.
- Don't use the piste colors for anything but piste difficulty and lifts.
- Don't add a dark mode: the band and the page already are the two grounds.
- Don't mark a state with a color alone: strong wind is written "Vent fort".
- Don't write a dash or a zero for a measure that is missing on a station page: leave it out.
- Don't type a text in a template or a script: add a key to the three catalogues, so no page shows two languages.
- Don't translate a resort name, and don't use a flag for a language.
- Don't build a ranking or a "best resort" badge: the list is sorted by a stated measure, nothing more.
