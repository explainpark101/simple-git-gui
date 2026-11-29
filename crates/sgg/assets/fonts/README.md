# Paperlogy SGG (cmap-trimmed)

Bundled faces used when Settings → UI Font is **Paperlogy** (or Paperlogy
Variable). Upstream Paperlogy maps ~8 392 Hangul syllables to **empty**
outlines, so the text engine never falls back to Malgun Gothic / Noto Sans KR.

These files keep only codepoints with real outlines (plus `U+0020`), matching
the `paperlogy-glyph-fallback` skill `unicode-range` data. Family name inside
the files: **Paperlogy SGG**.

## Regenerate

Requires installed Paperlogy TTFs (`%WINDIR%\Fonts\Paperlogy-*.ttf`) and Bun
with `subset-font` + `opentype.js` resolvable (e.g. `bun add subset-font opentype.js`
in a scratch directory, then run with that `node_modules` on `NODE_PATH`).

```bash
bun scripts/build-paperlogy-sgg.mjs crates/sgg/assets/fonts
```

Source faces: Paperlogy Regular / Medium / SemiBold / Bold (noonnu / PT&).
Unicode coverage: `scripts/paperlogy-unicode-range.txt`.
