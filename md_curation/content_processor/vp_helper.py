"""Thin Python shell over the Rust core (`md_curation._core`)."""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path
from typing import Iterable, Sequence

from md_curation import _core
from md_curation.content_processor import ocr_helper  # noqa: F401

VP_BLOCK_RE = re.compile(
  r"(<details(?:\s+open)?><summary>विश्वास-प्रस्तुतिः(?:\s*-\s*([^\n<]+))?</summary>\n\n)"
  r"(.*?)"
  r"(\n\n</details>)",
  re.S,
)

MULAM_BLOCK_RE = re.compile(
  r"<details(?:\s+open)?><summary>मूलम्(?:\s*-\s*[^\n<]+)?</summary>\n\n(.*?)\n\n</details>",
  re.S,
)

BLOCK_HEADER_RE = re.compile(r"^=== (\d{3,}) \| ([^\n]+) ===\s*$", re.M)


def _translate_vp_error(exc):
  msg = str(exc)
  if "मूलम् mismatch" in msg or "Validation failed" in msg:
    return AssertionError(msg)
  return exc


def extract_mulam_blocks(text):
  return _core.vp_extract_mulam_blocks(text)


def _iter_md_files(paths):
  return [Path(p) for p in _core.vp_iter_md_files([str(p) for p in paths])]


def snapshot_mulam(paths, snapshot_path=None):
  snap_arg = str(snapshot_path) if snapshot_path is not None else None
  if isinstance(paths, (str, Path)):
    return _core.vp_snapshot_mulam(str(paths), snap_arg)
  merged = {}
  for p in paths:
    merged.update(_core.vp_snapshot_mulam(str(p), None))
  if snapshot_path is not None:
    Path(snapshot_path).write_text(json.dumps(merged, ensure_ascii=False, indent=2), encoding="utf-8")
  return merged


def verify_mulam_invariance(md_path, *, expected_mulams=None, snapshot_path=None, snapshot_root=None, text=None):
  try:
    return _core.vp_verify_mulam_invariance(
      str(md_path),
      expected_mulams=list(expected_mulams) if expected_mulams is not None else None,
      snapshot_path=str(snapshot_path) if snapshot_path is not None else None,
      snapshot_root=str(snapshot_root) if snapshot_root is not None else None,
      text=text)
  except Exception as exc:
    raise _translate_vp_error(exc) from exc


def dump_vp_blocks(md_path, out_path=None):
  return _core.vp_dump_vp_blocks(str(md_path), str(out_path) if out_path is not None else None)


def parse_edited_vp_blocks(edited_text, *, preserve_verse_breaks=True):
  try:
    return _core.vp_parse_edited_vp_blocks(edited_text, preserve_verse_breaks=preserve_verse_breaks)
  except Exception as exc:
    raise _translate_vp_error(exc) from exc


def apply_vp_blocks(md_path, edited_path, *, proofreader="Gemini 4 Hydrogen", snapshot_path=None, snapshot_root=None, preserve_verse_breaks=True, validate=True, ignore_html_tags=("details", "summary", "img", "br"), strict_markers=True, check_headings=True):
  try:
    return _core.vp_apply_vp_blocks(
      str(md_path), str(edited_path),
      proofreader=proofreader,
      snapshot_path=str(snapshot_path) if snapshot_path is not None else None,
      snapshot_root=str(snapshot_root) if snapshot_root is not None else None,
      preserve_verse_breaks=preserve_verse_breaks,
      validate=validate,
      ignore_html_tags=list(ignore_html_tags),
      strict_markers=strict_markers,
      check_headings=check_headings)
  except Exception as exc:
    raise _translate_vp_error(exc) from exc


def audit_missing_vp_in_text(text, path="<text>"):
  return _core.vp_audit_missing_vp_in_text(text, str(path))


def audit_missing_vp_paths(paths):
  if isinstance(paths, (str, Path)):
    paths = [paths]
  return _core.vp_audit_missing_vp_paths([str(p) for p in paths])


def _build_arg_parser():
  parser = argparse.ArgumentParser(
    description="Dump, apply, snapshot, and verify विश्वास-प्रस्तुतिः blocks safely."
  )
  sub = parser.add_subparsers(dest="cmd", required=True)

  p_snap = sub.add_parser("snapshot", help="Snapshot मूलम् blocks to JSON")
  p_snap.add_argument("target", help="Markdown file or directory")
  p_snap.add_argument("snapshot_json", help="Output JSON snapshot path")

  p_dump = sub.add_parser("dump", help="Dump विश्वास-प्रस्तुतिः blocks to editable text")
  p_dump.add_argument("md_path", help="Source Markdown file")
  p_dump.add_argument("out_path", help="Destination .txt file")

  p_apply = sub.add_parser("apply", help="Apply edited dump back into Markdown")
  p_apply.add_argument("md_path", help="Target Markdown file")
  p_apply.add_argument("edited_path", help="Edited .txt dump file")
  p_apply.add_argument("--snapshot", default=None, help="Optional मूलम् snapshot JSON")
  p_apply.add_argument(
    "--proofreader",
    default="Gemini 4 Hydrogen",
    help="Proofreader name for frontmatter (pass empty string to skip)",
  )
  p_apply.add_argument(
    "--no-verse-breaks",
    action="store_true",
    help="Do not normalize two trailing spaces on non-final lines",
  )
  p_apply.add_argument(
    "--no-validate",
    action="store_true",
    help="Skip ocr_helper.validate_proofread_markdown check",
  )

  p_verify = sub.add_parser("verify", help="Verify मूलम् blocks against snapshot JSON")
  p_verify.add_argument("target", help="Markdown file or directory")
  p_verify.add_argument("snapshot_json", help="Snapshot JSON path")

  p_audit = sub.add_parser("audit-missing-vp", help="Audit files/dirs for missing विश्वास-प्रस्तुतिः wrappers")
  p_audit.add_argument("targets", nargs="+", help="Markdown file(s) or directory(ies)")

  return parser


def main(argv=None):
  args = _build_arg_parser().parse_args(argv)
  if args.cmd == "snapshot":
    snap = snapshot_mulam(args.target, args.snapshot_json)
    total = sum(len(v) for v in snap.values())
    print(f"Snapshotted {total} मूलम् blocks across {len(snap)} files -> {args.snapshot_json}")
    return 0
  if args.cmd == "dump":
    dumped = dump_vp_blocks(args.md_path, args.out_path)
    count = len(BLOCK_HEADER_RE.findall(dumped))
    print(f"Dumped {count} विश्वास-प्रस्तुतिः blocks from {Path(args.md_path).name} -> {args.out_path}")
    return 0
  if args.cmd == "apply":
    res = apply_vp_blocks(
      args.md_path,
      args.edited_path,
      proofreader=args.proofreader or None,
      snapshot_path=args.snapshot,
      preserve_verse_breaks=not args.no_verse_breaks,
      validate=not args.no_validate,
    )
    print(
      f"APPLIED & VERIFIED {Path(args.md_path).name}: {res['blocks']} VP blocks, "
      f"{len(res['flags'])} [[OLD|NEW]] flags, {res['mulams_verified']} मूलम् intact, ok={res['ok']}"
    )
    return 0
  if args.cmd == "verify":
    target = Path(args.target)
    root = target if target.is_dir() else None
    files = _iter_md_files([target])
    total = 0
    for f in files:
      total += verify_mulam_invariance(
        f, snapshot_path=args.snapshot_json, snapshot_root=root
      )
    print(f"VERIFIED {total} मूलम् blocks across {len(files)} files: 100% intact")
    return 0
  if args.cmd == "audit-missing-vp":
    findings = audit_missing_vp_paths(args.targets)
    for f in findings:
      print(f"[{f['kind']} {f['transition']} ov={f['overlap']:.2f}] {f['file']}:{f['line']} :: {f['preview']}")
    print(f"TOTAL missing-VP findings: {len(findings)}")
    return 0
  return 1


if __name__ == "__main__":
  raise SystemExit(main())
