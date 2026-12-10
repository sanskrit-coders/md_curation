"""Interleave a variant edition's mūlam into sarva-prastutiH host files.

When a variant recension or edition of a work must live alongside the canonical
text (rather than as a separate ``*_alt`` file), this module aligns the variant
verses to the canonical mūlam blocks and installs the variant pāṭha as an
alternate mūlam block inside ``सर्वाष् टीकाः``::

  <details><summary>सर्वाष् टीकाः</summary>

  <details><summary>मूलम्</summary>
  ...canonical...
  </details>

  <details><summary>मूलम् (<source>-पाठः)</summary>
  ...variant...
  </details>

  </details>

Conventions follow the variant-edition interleaving rules: insert an alternate
block only where the variant genuinely differs, wrap only clusters that gain
an alternate block, and create full new clusters for variant-only verses
instead of dropping them.

Pipeline stages (:func:`interleave_directory` runs them end to end):

1. :func:`wrap_bare_verses` — wrap stray bare verses into
   ``विश्वास-प्रस्तुतिः`` + ``मूलम्`` clusters in place.
2. :func:`align_verses` — monotonic word-level alignment of canonical mūlam
   blocks to variant verses, tolerant of sandhi/orthographic differences and
   merged-vs-split verse segmentation.
3. :func:`insert_alternate_mulas` — wrap differing clusters and insert the
   alternate blocks.
4. :func:`insert_variant_only_clusters` — new clusters for variant verses
   with no canonical counterpart.
"""

from __future__ import annotations

import argparse
import bisect
import dataclasses
import difflib
import json
import logging
import os
import sys
from collections import Counter

import regex

from md_curation.content_processor.details import common as dc

logger = logging.getLogger(__name__)

DEVA_DIGITS = "०१२३४५६७८९"


def deva_int(s: str) -> int:
  """Parse a Devanagari-digit string (also accepts ASCII digits)."""
  out = []
  for ch in s:
    if ch in DEVA_DIGITS:
      out.append(str(DEVA_DIGITS.index(ch)))
    elif ch.isascii() and ch.isdigit():
      out.append(ch)
    else:
      raise ValueError("not a digit: %r" % (ch,))
  return int("".join(out))


@dataclasses.dataclass(frozen=True)
class VariantConfig:
  """Tunable conventions for one variant-interleaving run."""

  source: str = "indike"
  alt_summary_template: str = "मूलम् ({source}-पाठः)"
  wrapper_title: str = "सर्वाष् टीकाः"
  vp_summary: str = "विश्वास-प्रस्तुतिः"
  mula_summary: str = "मूलम्"
  # Matches one variant-verse heading line; groups are (adhyaya, verse).
  heading_re: str = r"^## ([०-९0-9]+)\.([०-९0-9]+)\s*$"
  # Colophon lines and file-opening titles are paratext, never verses.
  colophon_marker: str = "इति श्री"
  title_drops: frozenset = frozenset()
  # Alignment thresholds (see align_verses).
  min_block_sim: float = 0.5
  merge_margin: float = 0.15
  skip_penalty: float = -0.5
  merge_penalty: float = -0.1
  min_len_ratio: float = 0.6
  max_len_ratio: float = 1.67

  @property
  def alt_summary(self) -> str:
    return self.alt_summary_template.format(source=self.source)


def norm_light(text: str) -> str:
  """Collapse whitespace and normalise spacing around daṇḍas for comparison."""
  text = regex.sub(r"[ \t\u200b]+", " ", text)
  text = regex.sub(r"\s*([।॥])\s*", r"\1 ", text)
  return text.strip()


def sig_text(text: str, width: int = 25) -> str:
  """Short sandhi-tolerant signature: Devanagari letters only, no spaces."""
  text = regex.sub(r"[॥।\s]+", "", text)
  return regex.sub(r"[^\u0900-\u097F]", "", text)[:width]


def is_speaker_line(line: str) -> bool:
  """Detect speaker-attribution lines (uvāca/ūcuḥ forms, incl. sandhi'd)."""
  n = norm_light(line)
  if len(n) >= 60:
    return False
  had_danda = "।" in n or "॥" in n
  s = regex.sub(r"[।॥\s\-–—:=]+$", "", n)
  # Normalise vowel length so mātrā spellings match (वूचतुः, ब्रह्मोवाच, ...).
  s = s.replace("ू", "ु").replace("ऊ", "उ")
  if regex.search(r"वाच$", s) or regex.search(r"वाअ$", s):
    return True
  if regex.search(r"[उु]च(त)?[ुु]ः$", s) or regex.search(r"[उऊ]चु$", s):
    return True
  if not had_danda and regex.search(r"आह$", s):
    return True
  return False


def is_chapter_header_line(line: str) -> bool:
  n = norm_light(line)
  return "ध्याय" in n and len(n) < 80 and "इति श्री" not in n


def is_colophon_block(text: str) -> bool:
  """A block whose every non-empty line is colophon-like."""
  lines = [norm_light(ln) for ln in text.splitlines() if norm_light(ln)]
  return bool(lines) and all(("इति" in ln or "ध्याय" in ln) for ln in lines)


def verse_similarity(a: str, b: str) -> float:
  """Whitespace-stripped SequenceMatcher ratio."""
  a = regex.sub(r"\s+", "", a)
  b = regex.sub(r"\s+", "", b)
  if not a or not b:
    return 0.0
  return difflib.SequenceMatcher(None, a, b, autojunk=False).ratio()


@dataclasses.dataclass
class VariantVerse:
  adh: int | None
  vno: int | None
  alt_text: str  # pending labels + verse: what goes into the alternate block
  verse_text: str  # verse only: what is matched against the canon


@dataclasses.dataclass
class CanonMula:
  file: str
  idx: int  # ordinal among the file's mūlam blocks
  full: str  # full mūlam body (labels merged, as in the host)
  verse: str  # label-stripped (used for matching)


@dataclasses.dataclass
class VariantAlignment:
  pairs: dict[int, list[int]]  # canon global idx -> [variant global idx]
  canon_only: list[int]
  var_only: list[int]


def parse_variant_text(
  text: str, config: VariantConfig | None = None
) -> list[VariantVerse]:
  """Parse a ``## <adh>.<verse>``-headed variant file into verses.

  Speaker/chapter-header lines attach forward to the next verse (mirroring how
  canonical editions merge them into the verse block); colophons, configured
  file-opening titles and letter-less debris are dropped.
  """
  config = config or VariantConfig()
  verses: list[VariantVerse] = []
  pending: list[str] = []
  adh = vno = None
  buf: list[str] = []

  def flush() -> None:
    nonlocal pending
    lab: list[str] = []
    verse: list[str] = []
    for ln in buf:
      if not norm_light(ln):
        continue
      n = norm_light(ln)
      if config.colophon_marker in ln or n in config.title_drops:
        continue
      if regex.fullmatch(r"[\s०-९॥।\-–—:=()\[\]]+", n):
        continue  # stray numbers/punctuation without letters
      if is_speaker_line(ln) or is_chapter_header_line(ln):
        lab.append(ln)
      else:
        verse.append(ln)
    if verse:
      verses.append(
        VariantVerse(
          adh=adh,
          vno=vno,
          alt_text="\n".join(pending + lab + verse),
          verse_text="\n".join(verse),
        )
      )
      pending = []
    elif lab:
      pending = pending + lab

  for line in text.splitlines(keepends=True):
    m = regex.match(config.heading_re, line.strip())
    if m:
      if adh is not None:
        flush()
      adh, vno, buf = deva_int(m.group(1)), deva_int(m.group(2)), []
    elif adh is not None and line.strip():
      buf.append(line)
  if adh is not None:
    flush()
  return verses


def strip_leading_labels(full: str) -> str:
  """Remove leading speaker/chapter-header lines from a mūlam body."""
  lines = [ln for ln in full.splitlines() if norm_light(ln)]
  k = 0
  while k < len(lines) and (
    is_speaker_line(lines[k]) or is_chapter_header_line(lines[k])
  ):
    k += 1
  return "\n".join(lines[k:])


def parse_canon_text(
  text: str, filename: str = "", config: VariantConfig | None = None
) -> list[CanonMula]:
  """Extract top-level ``मूलम्`` blocks from one host file, in order."""
  config = config or VariantConfig()
  items: list[CanonMula] = []
  for block in dc.parse_details(text):
    if block.depth != 0 or block.title != config.mula_summary:
      continue
    full = block.body_raw.strip("\n")
    items.append(
      CanonMula(
        file=filename, idx=len(items), full=full, verse=strip_leading_labels(full)
      )
    )
  return items


def _vlen(verse_part: str) -> int:
  return len(regex.sub(r"\s+", "", verse_part)) or 1


def align_verses(
  canon: list[CanonMula],
  variant: list[VariantVerse],
  config: VariantConfig | None = None,
) -> VariantAlignment:
  """Monotonically align canonical mūlams to variant verses.

  Word-level signatures drive a global difflib pass; length-mismatched equal
  anchors are broken and contiguous non-equal runs are re-solved with a small
  span DP supporting skips and (2,1)/(1,2) merges. Pairs below
  ``min_block_sim`` are left unpaired rather than fabricated.
  """
  config = config or VariantConfig()
  # Colophons and label-only blocks never pair.
  alive = [
    gi
    for gi, c in enumerate(canon)
    if not is_colophon_block(c.full) and sig_text(c.verse)
  ]
  pre_excluded = [gi for gi in range(len(canon)) if gi not in set(alive)]
  back = {a: gi for a, gi in enumerate(alive)}
  cs = [sig_text(canon[gi].verse) for gi in alive]
  vs = [sig_text(v.verse_text) for v in variant]
  sm = difflib.SequenceMatcher(None, cs, vs, autojunk=False)

  # Break length-mismatched equal anchors into replace spans.
  suspect = set()
  for o, i1, i2, j1, j2 in sm.get_opcodes():
    if o != "equal":
      continue
    for k in range(i2 - i1):
      r = _vlen(canon[back[i1 + k]].verse) / _vlen(variant[j1 + k].verse_text)
      if r > config.max_len_ratio or r < config.min_len_ratio:
        suspect.add(i1 + k)
  merged: list[tuple] = []
  for o, i1, i2, j1, j2 in sm.get_opcodes():
    if o == "equal":
      run: list[int] = []
      for k in range(i2 - i1):
        if (i1 + k) in suspect:
          if run:
            merged.append(
              (
                "equal",
                run[0],
                run[-1] + 1,
                j1 + (run[0] - i1),
                j1 + (run[-1] - i1) + 1,
              )
            )
            run = []
          merged.append(("replace", i1 + k, i1 + k + 1, j1 + k, j1 + k + 1))
        else:
          run.append(i1 + k)
      if run:
        merged.append(
          ("equal", run[0], run[-1] + 1, j1 + (run[0] - i1), j1 + (run[-1] - i1) + 1)
        )
    else:
      merged.append((o, i1, i2, j1, j2))
  # Coalesce runs of non-equal ops into super-spans (DP keeps skip
  # transitions at identical cost, so this only adds merge options).
  ops: list[tuple] = []
  for o, i1, i2, j1, j2 in merged:
    if (
      ops
      and ops[-1][0] in ("replace", "insert", "delete")
      and o in ("replace", "insert", "delete")
      and ops[-1][2] == i1
      and ops[-1][4] == j1
    ):
      ops[-1] = ("replace", ops[-1][1], i2, ops[-1][3], j2)
    else:
      ops.append((o, i1, i2, j1, j2))

  pair: dict[int, list[int]] = {}
  canon_only: list[int] = list(pre_excluded)
  var_only: list[int] = []

  def dp_span(
    ci_list: list[int], vj_list: list[int]
  ) -> list[tuple[tuple[int, int], int, int]]:
    m, n = len(ci_list), len(vj_list)
    sim = [
      [verse_similarity(canon[ci].verse, variant[vj].verse_text) for vj in vj_list]
      for ci in ci_list
    ]

    def concat_c(a0: int, a1: int) -> str:
      return "\n".join(canon[ci_list[a]].verse for a in range(a0, a1))

    def concat_v(b0: int, b1: int) -> str:
      return "\n".join(variant[vj_list[b]].verse_text for b in range(b0, b1))

    best = [[-1e9] * (n + 1) for _ in range(m + 1)]
    arg: list[list[tuple[int, int] | None]] = [[None] * (n + 1) for _ in range(m + 1)]
    best[0][0] = 0.0
    for a in range(m + 1):
      for b in range(n + 1):
        if a == 0 and b == 0:
          continue
        top, move = -1e9, None
        if a > 0 and b > 0:
          if sim[a - 1][b - 1] >= config.min_block_sim:
            cand = best[a - 1][b - 1] + sim[a - 1][b - 1]
          else:
            # Same as skipping both; post-hoc breaks it into unpaired.
            cand = best[a - 1][b - 1] + 2 * config.skip_penalty
          if cand > top:
            top, move = cand, (1, 1)
        if a > 0:
          cand = best[a - 1][b] + config.skip_penalty
          if cand > top:
            top, move = cand, (1, 0)
        if b > 0:
          cand = best[a][b - 1] + config.skip_penalty
          if cand > top:
            top, move = cand, (0, 1)
        if a > 1 and b > 0:
          smg = verse_similarity(concat_c(a - 2, a), concat_v(b - 1, b))
          if smg >= max(sim[a - 2][b - 1], sim[a - 1][b - 1]) + config.merge_margin:
            cand = best[a - 2][b - 1] + smg + config.merge_penalty
            if cand > top:
              top, move = cand, (2, 1)
        if a > 0 and b > 1:
          smg = verse_similarity(concat_c(a - 1, a), concat_v(b - 2, b))
          if smg >= max(sim[a - 1][b - 2], sim[a - 1][b - 1]) + config.merge_margin:
            cand = best[a - 1][b - 2] + smg + config.merge_penalty
            if cand > top:
              top, move = cand, (1, 2)
        best[a][b], arg[a][b] = top, move
    out = []
    a, b = m, n
    while a > 0 or b > 0:
      t = arg[a][b]
      assert t is not None
      out.append((t, a, b))
      a -= t[0]
      b -= t[1]
    return list(reversed(out))

  for o, i1, i2, j1, j2 in ops:
    if o == "equal":
      for k in range(i2 - i1):
        pair[back[i1 + k]] = [j1 + k]
    elif o == "replace":
      for (t, a, b) in dp_span(
        [back[i] for i in range(i1, i2)], list(range(j1, j2))
      ):
        cis = [back[i] for i in range(i1 + a - t[0], i1 + a)]
        vjs = list(range(j1 + b - t[1], j1 + b))
        if t == (1, 1):
          if (
            verse_similarity(canon[cis[0]].verse, variant[vjs[0]].verse_text)
            >= config.min_block_sim
          ):
            pair[cis[0]] = vjs
          else:
            canon_only.append(cis[0])
            var_only.append(vjs[0])
        elif t == (2, 1):
          if (
            verse_similarity(
              "\n".join(canon[c].verse for c in cis), variant[vjs[0]].verse_text
            )
            >= config.min_block_sim
          ):
            # Attach merged variant text to the FIRST canon block only.
            pair[cis[0]] = vjs
            canon_only.extend(cis[1:])
          else:
            canon_only.extend(cis)
            var_only.extend(vjs)
        elif t == (1, 2):
          if (
            verse_similarity(
              canon[cis[0]].verse,
              "\n".join(variant[v].verse_text for v in vjs),
            )
            >= config.min_block_sim
          ):
            pair[cis[0]] = vjs
          else:
            canon_only.extend(cis)
            var_only.extend(vjs)
        elif t == (1, 0):
          canon_only.extend(cis)
        else:
          var_only.extend(vjs)
    elif o == "insert":
      var_only.extend(range(j1, j2))
    else:
      canon_only.extend(back[i] for i in range(i1, i2))
  return VariantAlignment(pairs=pair, canon_only=canon_only, var_only=var_only)


def build_alt_map(
  alignment: VariantAlignment,
  canon: list[CanonMula],
  variant: list[VariantVerse],
) -> dict[int, str]:
  """Map canon global idx -> alternate-block text, only where texts differ."""
  altmap: dict[int, str] = {}
  for ci, vjs in sorted(alignment.pairs.items()):
    alt = "\n".join(variant[v].alt_text for v in vjs).strip("\n")
    if norm_light(canon[ci].full) != norm_light(alt):
      altmap[ci] = alt
  return altmap


def detect_gap(text: str, default: str = "\n\n") -> str:
  """Most common byte gap between consecutive top-level blocks."""
  spans = dc.get_top_level_detail_spans(text)
  gaps = Counter(text[e1:s2] for (_, e1), (s2, _) in zip(spans, spans[1:]) if s2 > e1)
  return gaps.most_common(1)[0][0] if gaps else default


def host_clusters(
  host_text: str, config: VariantConfig | None = None
) -> list[tuple[dc.DetailBlock, dc.DetailBlock]]:
  """Consecutive top-level (VP, mūlam-or-wrapper) cluster pairs."""
  config = config or VariantConfig()

  def is_vp(title: str) -> bool:
    return title == config.vp_summary or title.startswith(config.vp_summary + " ")

  blocks = [b for b in dc.parse_details(host_text) if b.depth == 0]
  clusters = []
  k = 0
  while k + 1 < len(blocks):
    if is_vp(blocks[k].title) and blocks[k + 1].title in (
      config.mula_summary,
      config.wrapper_title,
    ):
      clusters.append((blocks[k], blocks[k + 1]))
      k += 2
    else:
      k += 1
  return clusters


def insert_alternate_mulas(
  host_text: str,
  items: list[tuple[int, CanonMula]],
  altmap: dict[int, str],
  config: VariantConfig | None = None,
) -> str:
  """Rebuild one host file, wrapping clusters that gain an alternate block.

  ``items`` holds ``(global canon idx, CanonMula)`` in document order (as
  produced for the file by the global parse); ``altmap`` maps global idx to
  alternate text.
  """
  config = config or VariantConfig()
  mu_blocks = [
    b
    for b in dc.parse_details(host_text)
    if b.depth == 0 and b.title == config.mula_summary
  ]
  assert len(mu_blocks) == len(items), (
    "mūlam block count drifted: %d blocks vs %d parsed" % (len(mu_blocks), len(items))
  )
  out: list[str] = []
  pos = 0
  for block, (gi, _cm) in zip(mu_blocks, items):
    out.append(host_text[pos : block.start])
    clean = block.body_raw.strip("\n")
    if gi in altmap:
      out.append(
        "<details><summary>%s</summary>\n\n<details><summary>%s</summary>\n\n%s\n</details>"
        "\n\n<details><summary>%s</summary>\n\n%s\n</details>\n\n</details>"
        % (
          config.wrapper_title,
          config.mula_summary,
          clean,
          config.alt_summary,
          altmap[gi].strip("\n"),
        )
      )
    else:
      out.append(block.raw)
    pos = block.end
  out.append(host_text[pos:])
  return "".join(out)


def new_variant_cluster(
  variant_text: str, gap: str = "\n  \n\n", config: VariantConfig | None = None
) -> str:
  """A standalone cluster for variant-only text (VP + variant-only mūlam)."""
  config = config or VariantConfig()
  t = variant_text.strip("\n")
  return (
    "<details open><summary>%s</summary>\n\n%s</details>" % (config.vp_summary, t)
    + gap
    + "<details><summary>%s</summary>\n\n<details><summary>%s</summary>\n\n%s</details>\n\n</details>"
    % (config.wrapper_title, config.alt_summary, t)
  )


def insert_variant_only_clusters(
  host_text: str,
  canon_here: list[CanonMula],
  inserts: list[tuple[int, str]],
  config: VariantConfig | None = None,
) -> str:
  """Insert new clusters for variant-only verses after given canon file-idx.

  ``inserts`` holds ``(canon file-idx, variant cluster text)``; multiple
  inserts after the same block keep variant order.
  """
  config = config or VariantConfig()
  by_anchor: dict[int, list[str]] = {}
  for ci, text in inserts:
    by_anchor.setdefault(ci, []).append(text)
  if not by_anchor:
    return host_text
  clusters = host_clusters(host_text, config)
  assert len(clusters) == len(canon_here), (
    "cluster count drifted: %d clusters vs %d mūlams" % (len(clusters), len(canon_here))
  )
  gap = detect_gap(host_text)
  edits: list[tuple[int, str]] = []
  for ci, texts in sorted(by_anchor.items()):
    m_end = clusters[ci][1].end
    edits.append(
      (m_end, "".join(gap + new_variant_cluster(t, gap, config) for t in texts))
    )
  out: list[str] = []
  pos = 0
  for at, txt in sorted(edits):
    out.append(host_text[pos:at])
    out.append(txt)
    pos = at
  out.append(host_text[pos:])
  return "".join(out)


def _bare_kind(line: str) -> str:
  n = norm_light(line)
  if not n:
    return "blank"
  if regex.fullmatch(r"[०-९ ]+॥", n):
    return "N"
  if n.strip() == "(" or n.strip() == "((":
    return "P"
  if is_speaker_line(line) or is_chapter_header_line(line):
    return "L"
  if "इति श्री" in n or "समाप्तम्" in n:
    return "C"
  if "।" in n or "॥" in n:
    return "V"
  return "?"


def wrap_bare_verses(
  host_text: str, config: VariantConfig | None = None
) -> tuple[str, dict]:
  """Wrap stray bare verses into VP + mūlam clusters; re-attach strays.

  Bare speaker labels stay bare; a lone ``(`` or bare verse number is appended
  to the preceding mūlam block instead of becoming a cluster. Returns
  ``(new_text, report)``.
  """
  config = config or VariantConfig()
  body_off = 0
  body = host_text
  if host_text.startswith("+++"):
    i = host_text.find("\n+++", 3)
    if i != -1:
      body_off = i + 4
      body = host_text[body_off:]
  spans = dc.get_top_level_detail_spans(body)
  masked = list(body)
  for s, e in spans:
    for k in range(s, e):
      if masked[k] != "\n":
        masked[k] = " "
  masked_s = "".join(masked)
  blines = body.splitlines()
  mlines = masked_s.splitlines()
  line_starts = [0]
  for m in regex.finditer(r"\n", body):
    line_starts.append(m.end())

  def line_of(off: int) -> int:
    return bisect.bisect_right(line_starts, off) - 1

  inblock = [False] * len(blines)
  for s, e in spans:
    for li in range(line_of(s), line_of(max(s, e - 1)) + 1):
      if 0 <= li < len(inblock):
        inblock[li] = True
  # Bare runs (blank lines don't break a run).
  runs: list[list[int]] = []
  cur: list[int] = []
  for li, (b, m) in enumerate(zip(blines, mlines)):
    if m.strip():
      cur.append(li)
    elif b.strip():
      if cur:
        runs.append(cur)
        cur = []
  if cur:
    runs.append(cur)

  def line_off(li: int, end: bool = False) -> int:
    o = sum(len(x) + 1 for x in blines[:li])
    return o + (len(blines[li]) if end else 0)

  gap_in = "\n  \n\n"
  ops: list[tuple[int, int, str]] = []
  report: dict = {"wrapped": [], "appended": [], "left_bare": []}
  top_blocks = [b for b in dc.parse_details(body) if b.depth == 0]

  def append_back(li: int, raw_line: str) -> None:
    """Re-attach a stray mark (lone paren/number) to the preceding mūlam."""
    bare = norm_light(raw_line)
    lead = len(raw_line) - len(raw_line.lstrip(" "))
    bs = line_off(li) + lead
    be = bs + len(raw_line.strip(" "))
    prev = [sp for sp in spans if sp[1] <= bs]
    if not prev:
      report["left_bare"].append((li, bare[:40]))
      return
    ps, pe = prev[-1]
    prev_block = next(b for b in top_blocks if b.start == ps)
    target = pe - len("</details>")
    if prev_block.title == config.wrapper_title:
      inn = [m.start() for m in regex.finditer(r"</details>", body[ps:pe])]
      target = ps + inn[0]
    ops.append((body_off + target, body_off + target, " " + bare))
    ops.append((body_off + bs, body_off + be, ""))
    report["appended"].append(bare[:40])

  for run in runs:
    kinds = [_bare_kind(mlines[li]) for li in run]
    if not kinds or set(kinds) <= {"L", "C", "?"}:
      continue
    # Leading stray marks attach backward; they never start a cluster.
    rest = [(li, k) for li, k in zip(run, kinds)]
    while rest and rest[0][1] in ("N", "P"):
      li, _ = rest.pop(0)
      append_back(li, mlines[li])
    if not rest:
      continue
    # Chunk the rest: labels attach forward to the next verse; a ॥-line
    # closes the chunk; "(" and bare numbers attach backward (doubt mark /
    # split verse number belonging to the preceding verse); colophons stay
    # bare in place.
    chunks: list[list[int]] = []
    cur: list[int] = []
    for pos, (li, k) in enumerate(rest):
      ln = blines[li]
      if not norm_light(ln):
        if cur:
          cur.append(li)
        continue
      if k == "C":
        if cur and any(_bare_kind(mlines[x]) in ("V", "?") for x in cur):
          chunks.append(cur)
          cur = []
        continue
      if k in ("N", "P"):
        if cur:
          cur.append(li)
          chunks.append(cur)
          cur = []
        elif chunks:
          chunks[-1].append(li)
        else:
          append_back(li, ln)
        continue
      cur.append(li)
      nxt = rest[pos + 1][1] if pos + 1 < len(rest) else None
      if "॥" in ln:
        chunks.append(cur)
        cur = []
      elif nxt == "L" and k in ("V", "?"):
        chunks.append(cur)
        cur = []
    if cur:
      if any(_bare_kind(mlines[li]) in ("V", "?") for li in cur):
        chunks.append(cur)
        cur = []
    leftover = [blines[li] for li in cur if norm_light(blines[li])]
    if not chunks:
      continue
    if any(_bare_kind(mlines[li]) == "C" for li in run):
      # Colophon-adjacent bare text: keep colophons in place with per-chunk
      # replacements (never merge paratext into verse clusters).
      for ch in chunks:
        txt = "\n".join(blines[li] for li in ch).strip("\n")
        rs = line_off(ch[0])
        re_ = line_off(ch[-1], end=True)
        ops.append(
          (
            body_off + rs,
            body_off + re_,
            "<details open><summary>%s</summary>\n\n%s</details>" % (config.vp_summary, txt)
            + gap_in
            + "<details><summary>%s</summary>\n\n%s</details>" % (config.mula_summary, txt),
          )
        )
    else:
      # Replace the whole run span, appending trailing labels after the last
      # cluster and normalising interior blank lines to the standard gap.
      parts = []
      for ch in chunks:
        txt = "\n".join(blines[li] for li in ch).strip("\n")
        parts.append(
          "<details open><summary>%s</summary>\n\n%s</details>" % (config.vp_summary, txt)
          + gap_in
          + "<details><summary>%s</summary>\n\n%s</details>" % (config.mula_summary, txt)
        )
      if leftover:
        parts.append("\n".join(leftover))
      rs = line_off(rest[0][0])
      re_ = line_off(run[-1], end=True)
      ops.append((body_off + rs, body_off + re_, gap_in.join(parts)))
    report["wrapped"].append((run[0], len(chunks)))
  newt = host_text
  for s, e, txt in sorted(ops, reverse=True):
    newt = newt[:s] + txt + newt[e:]
  return newt, report


def audit_alignment(
  alignment: VariantAlignment,
  canon: list[CanonMula],
  variant: list[VariantVerse],
  window: int = 40,
) -> dict:
  """Flag alternate text overlapping a NEIGHBOR canon block.

  Returns ``{"forward": [...], "backward": [...]}`` with
  ``(canon_idx, neighbor_idx, fragment)`` entries. Forward spill (variant
  merged forward over split canon verses) is the honest record of a
  segmentation difference; backward spill deserves a second look.
  """
  order = sorted(range(len(canon)))

  def nrm(t: str) -> str:
    return regex.sub(r"\s+", "", regex.sub(r"[^\u0900-\u097F]", "", t))

  canon_n = {ci: nrm(canon[ci].full) for ci in order}
  fwd, bwd = [], []
  for ci, vjs in sorted(alignment.pairs.items()):
    alt = "\n".join(variant[v].alt_text for v in vjs)
    if norm_light(canon[ci].full) == norm_light(alt):
      continue
    anchors = set()
    for ln in alt.splitlines():
      a = nrm(ln)
      if len(a) >= window:
        anchors.add(a[:window])
    own = canon_n[ci]
    for nb in (ci - 1, ci + 1):
      if nb not in canon_n:
        continue
      for a in anchors:
        if a in canon_n[nb] and a not in own:
          (bwd if nb < ci else fwd).append((ci, nb, a[:50]))
          break
  return {"forward": fwd, "backward": bwd}


def interleave_directory(
  host_dir: str,
  variant_text: str,
  config: VariantConfig | None = None,
) -> tuple[dict[str, str], dict]:
  """End-to-end variant interleaving over a directory of host files.

  Host files are processed in sorted order and alignment is monotonic across
  the whole sequence. Returns ``(new_texts, report)``; the caller writes
  files. The report is JSON-serialisable (suitable for an ``_index.md``
  interleaving block).
  """
  config = config or VariantConfig()
  host_files = sorted(
    fn for fn in os.listdir(host_dir) if fn.endswith(".md") and not fn.startswith("_")
  )
  wrapped: dict[str, str] = {}
  canon: list[CanonMula] = []
  per_file_count: dict[str, int] = {}
  for fn in host_files:
    with open(os.path.join(host_dir, fn), encoding="utf-8") as f:
      text = f.read()
    new_text, _ = wrap_bare_verses(text, config)
    wrapped[fn] = new_text
    for m in parse_canon_text(new_text, fn, config):
      m.idx = per_file_count.get(fn, 0)
      per_file_count[fn] = m.idx + 1
      canon.append(m)
  variant = parse_variant_text(variant_text, config)
  alignment = align_verses(canon, variant, config)
  altmap = build_alt_map(alignment, canon, variant)

  new_texts: dict[str, str] = {}
  by_file: dict[str, list[tuple[int, CanonMula]]] = {}
  for gi, c in enumerate(canon):
    by_file.setdefault(c.file, []).append((gi, c))
  for fn in host_files:
    items = by_file.get(fn, [])
    new_texts[fn] = insert_alternate_mulas(
      wrapped[fn], items, {gi: altmap[gi] for gi, _ in items if gi in altmap}, config
    )
  # Variant-only clusters, anchored after the preceding paired canon block.
  var_to_canon = {v: ci for ci, vjs in alignment.pairs.items() for v in vjs}
  anchor: dict[tuple[str, int], list[str]] = {}
  inserted: list[tuple] = []
  for v in sorted(set(range(len(variant))) - set(var_to_canon)):
    prev = [u for u in range(v - 1, -1, -1) if u in var_to_canon]
    if not prev:
      continue  # variant text before the first pairing: noted, not placed
    ci = var_to_canon[prev[0]]
    c = canon[ci]
    anchor.setdefault((c.file, c.idx), []).append(variant[v].alt_text.strip("\n"))
    inserted.append((variant[v].adh, variant[v].vno, c.file, c.idx))
  for fn in host_files:
    items = by_file.get(fn, [])
    jobs = [
      (next(n for n, (_, c) in enumerate(items) if c.idx == ci), t)
      for (f, ci), ts in anchor.items()
      if f == fn
      for t in ts
    ]
    if jobs:
      ordinal = [CanonMula(fn, n, c.full, c.verse) for n, (_, c) in enumerate(items)]
      new_texts[fn] = insert_variant_only_clusters(new_texts[fn], ordinal, jobs, config)

  def incipit(t: str, n: int = 60) -> str:
    return norm_light(t)[:n]

  spills = audit_alignment(alignment, canon, variant)
  report = {
    "source": config.source,
    "alt_summary": config.alt_summary,
    "files": host_files,
    "canon_blocks": len(canon),
    "paired": len(alignment.pairs),
    "alt_blocks": len(altmap),
    "variant_only_inserted": inserted,
    "canon_only": [
      (canon[c].file, canon[c].idx, incipit(canon[c].full)) for c in alignment.canon_only
    ],
    "spillover_forward": spills["forward"],
    "spillover_backward": spills["backward"],
  }
  return new_texts, report


def main(argv: list[str] | None = None) -> int:
  parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
  parser.add_argument("--host-dir", required=True, help="sarva-prastutiH-style host directory")
  parser.add_argument("--variant", required=True, help="##-headed variant mūlam file")
  parser.add_argument("--source", default="indike", help="variant source id")
  parser.add_argument(
    "--title-drops",
    default="",
    help="comma-separated file-opening titles to drop as paratext",
  )
  parser.add_argument("--apply", action="store_true", help="write files (default: dry run)")
  parser.add_argument("--report", default="", help="write JSON report here")
  args = parser.parse_args(argv)
  with open(args.variant, encoding="utf-8") as f:
    variant_text = f.read()
  config = VariantConfig(
    source=args.source,
    title_drops=frozenset(t for t in args.title_drops.split(",") if t),
  )
  new_texts, report = interleave_directory(args.host_dir, variant_text, config)
  print(
    "canon=%d paired=%d alt=%d variant-only=%d"
    % (
      report["canon_blocks"],
      report["paired"],
      report["alt_blocks"],
      len(report["variant_only_inserted"]),
    )
  )
  if args.report:
    with open(args.report, "w", encoding="utf-8") as f:
      json.dump(report, f, indent=1, ensure_ascii=False)
  if not args.apply:
    print("dry run: pass --apply to write")
    return 0
  changed = 0
  for fn, text in new_texts.items():
    path = os.path.join(args.host_dir, fn)
    with open(path, encoding="utf-8") as f:
      old = f.read()
    if old != text:
      with open(path, "w", encoding="utf-8") as f:
        f.write(text)
      changed += 1
  print("wrote %d changed files" % changed)
  return 0


if __name__ == "__main__":
  sys.exit(main())
