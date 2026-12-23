#!/usr/bin/env bash
# SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
# SPDX-License-Identifier: Apache-2.0

# Writes assets/logo/ubac-preview.png, the image every page names in its `og:image` (issue #127).
#
# A link preview shows a PNG or a JPEG, never an SVG, at 1200 x 630. The image is the mark of
# assets/logo/ubac-dark.svg, its polygons read from that file, four times its size in the middle
# of the near-black ground of the band (`primary` in DESIGN.md, `--nuit` in web/style.css). It
# holds no text, so it is the same in every language and depends on no font of the machine, and
# the mark stays inside the central square that a square crop keeps.
#
# Needs rsvg-convert, from librsvg. Run it again after a change to the logo: `make preview-image`.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOGO="${ROOT}/assets/logo/ubac-dark.svg"
OUTPUT="${ROOT}/assets/logo/ubac-preview.png"

# The size of the image, the one crates/ubac-web/src/pages/frame.rs gives in `og:image:width`
# and `og:image:height`.
WIDTH=1200
HEIGHT=630
# `primary` in DESIGN.md: the ground of the band.
GROUND="#111315"
# The mark spans x 6 to 114 and y 16 to 104 of its 120 x 120 view box, around its centre at
# (60, 60). Four times its size, that centre goes to the centre of the image: 600 - 4 x 60 = 360
# and 315 - 4 x 60 = 75.
SCALE=4
LEFT=360
TOP=75

if ! command -v rsvg-convert >/dev/null 2>&1; then
  echo "rsvg-convert is missing: install librsvg" >&2
  exit 1
fi

POLYGONS="$(grep '<polygon ' "${LOGO}")"
if [[ -z "${POLYGONS}" ]]; then
  echo "no polygon in ${LOGO}" >&2
  exit 1
fi

SOURCE="$(mktemp)"
trap 'rm -f "${SOURCE}"' EXIT

cat >"${SOURCE}" <<EOF
<svg xmlns="http://www.w3.org/2000/svg" width="${WIDTH}" height="${HEIGHT}" viewBox="0 0 ${WIDTH} ${HEIGHT}">
  <rect width="${WIDTH}" height="${HEIGHT}" fill="${GROUND}"/>
  <g transform="translate(${LEFT} ${TOP}) scale(${SCALE})">
${POLYGONS}
  </g>
</svg>
EOF

rsvg-convert --format png --width "${WIDTH}" --height "${HEIGHT}" --output "${OUTPUT}" "${SOURCE}"
echo "wrote ${OUTPUT}"
