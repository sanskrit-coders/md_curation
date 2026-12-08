"""Optional dependencies and packaging import checks for md_curation."""
import subprocess
import sys


def test_all_modules_import_without_doc_curation():
  code = """
import importlib, pkgutil, sys, md_curation
count = 0
for info in pkgutil.walk_packages(md_curation.__path__, md_curation.__name__ + "."):
  mod = importlib.import_module(info.name)
  assert mod is not None
  count += 1
assert count > 0
assert "doc_curation" not in sys.modules, "Top-level import pulled in doc_curation!"
"""
  res = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True)
  assert res.returncode == 0, f"STDOUT:\n{res.stdout}\nSTDERR:\n{res.stderr}"
