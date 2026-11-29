/**
 * Build cmap-trimmed Paperlogy faces for GPUI (native equivalent of CSS
 * unicode-range from paperlogy-glyph-fallback).
 *
 * Usage (from repo root, with Bun + fontkit deps available):
 *   bun add -d subset-font opentype.js   # once, or use a scratch dir
 *   bun scripts/build-paperlogy-sgg.mjs crates/sgg/assets/fonts
 *
 * Expects system Paperlogy TTFs (edit SOURCES if installed elsewhere).
 */
import fs from "fs";
import path from "path";
import { fileURLToPath } from "url";
import { createRequire } from "module";

const require = createRequire(import.meta.url);
const subsetFont = require("subset-font");
const opentype = require("opentype.js");

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FAMILY = "Paperlogy SGG";
const RANGE_FILE = path.join(__dirname, "paperlogy-unicode-range.txt");
const OUT_DIR = process.argv[2];
if (!OUT_DIR) {
  console.error("Usage: bun scripts/build-paperlogy-sgg.mjs <out-dir>");
  process.exit(1);
}

const WIN = process.env.WINDIR || "C:/Windows";
const SOURCES = [
  {
    src: path.join(WIN, "Fonts/Paperlogy-Regular.ttf"),
    out: "PaperlogySGG-Regular.ttf",
    weight: 400,
  },
  {
    src: path.join(WIN, "Fonts/Paperlogy-Medium.ttf"),
    out: "PaperlogySGG-Medium.ttf",
    weight: 500,
  },
  {
    src: path.join(WIN, "Fonts/Paperlogy-SemiBold.ttf"),
    out: "PaperlogySGG-SemiBold.ttf",
    weight: 600,
  },
  {
    src: path.join(WIN, "Fonts/Paperlogy-Bold.ttf"),
    out: "PaperlogySGG-Bold.ttf",
    weight: 700,
  },
];

function parseUnicodeRange(text) {
  const cps = new Set();
  for (const part of text.split(",")) {
    const token = part.trim();
    if (!token) continue;
    const m = /^U\+([0-9A-Fa-f]+)(?:-([0-9A-Fa-f]+))?$/.exec(token);
    if (!m) throw new Error(`bad unicode-range token: ${token}`);
    const a = parseInt(m[1], 16);
    const b = m[2] ? parseInt(m[2], 16) : a;
    for (let cp = a; cp <= b; cp++) cps.add(cp);
  }
  // Skill: always keep U+0020.
  cps.add(0x20);
  return [...cps].sort((x, y) => x - y);
}

function setName(font, key, value) {
  if (!font.names.windows) font.names.windows = {};
  if (!font.names.windows[key]) font.names.windows[key] = {};
  font.names.windows[key].en = value;
  if (font.names.macintosh) {
    if (!font.names.macintosh[key]) font.names.macintosh[key] = {};
    font.names.macintosh[key].en = value;
  }
  if (font.names[key] && typeof font.names[key] === "object") {
    font.names[key].en = value;
  }
}

function renameFamily(ttfBuffer, family, weight) {
  const font = opentype.parse(
    ttfBuffer.buffer.slice(
      ttfBuffer.byteOffset,
      ttfBuffer.byteOffset + ttfBuffer.byteLength,
    ),
  );
  const subfamily =
    weight === 700
      ? "Bold"
      : weight === 600
        ? "SemiBold"
        : weight === 500
          ? "Medium"
          : "Regular";
  const full = `${family} ${subfamily}`;
  const ps = `PaperlogySGG-${subfamily}`;
  setName(font, "fontFamily", family);
  setName(font, "fontSubfamily", subfamily);
  setName(font, "fullName", full);
  setName(font, "postScriptName", ps);
  setName(font, "preferredFamily", family);
  setName(font, "preferredSubfamily", subfamily);
  setName(font, "uniqueID", `1.001;SGG;${ps}`);
  return Buffer.from(font.toArrayBuffer());
}

const rangeText = fs.readFileSync(RANGE_FILE, "utf8").trim();
const codepoints = parseUnicodeRange(rangeText);
const text = String.fromCodePoint(...codepoints);
console.log(`codepoints: ${codepoints.length}`);

fs.mkdirSync(OUT_DIR, { recursive: true });

for (const face of SOURCES) {
  if (!fs.existsSync(face.src)) {
    console.error(`missing source font: ${face.src}`);
    process.exit(1);
  }
  const input = fs.readFileSync(face.src);
  const subsetted = await subsetFont(input, text, { targetFormat: "sfnt" });
  const renamed = renameFamily(Buffer.from(subsetted), FAMILY, face.weight);
  const dest = path.join(OUT_DIR, face.out);
  fs.writeFileSync(dest, renamed);
  console.log(`wrote ${dest} (${renamed.length} bytes)`);
}
