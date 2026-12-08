"""A setuptools based setup module."""

from os import path
from setuptools import find_packages, setup

here = path.abspath(path.dirname(__file__))

long_description = ""
try:
  with open(path.join(here, "README.md"), encoding="utf-8") as f:
    long_description = f.read()
except IOError:
  long_description = ""

with open(path.join(here, "requirements.txt"), encoding="utf-8") as f:
  install_reqs = [
    s for s in [line.split("#", 1)[0].strip(" \t\n") for line in f] if s != ""
  ]

with open(path.join(here, "extras.txt"), encoding="utf-8") as f:
  install_extras = [
    s for s in [line.split("#", 1)[0].strip(" \t\n") for line in f] if s != ""
  ]

setup(
  name="md_curation",
  version="0.1.0",
  description="Markdown curation toolkit: frontmatter, sections, details blocks, footnotes, includes, and library transforms.",
  long_description=long_description,
  long_description_content_type="text/markdown",
  url="https://github.com/sanskrit-coders/md_curation",
  author="Sanskrit programmers",
  author_email="sanskrit-programmers@googlegroups.com",
  license="MIT",
  classifiers=[
    "Development Status :: 5 - Production/Stable",
    "Intended Audience :: Education",
    "Topic :: Text Processing :: Linguistic",
    "License :: OSI Approved :: MIT License",
    "Programming Language :: Python :: 3",
  ],
  keywords="markdown hugo frontmatter sanskrit curation",
  packages=find_packages(exclude=["contrib", "docs", "tests"]),
  install_requires=install_reqs,
  extras_require={
    "test": ["pytest"],
    "extras": install_extras,
    "all": install_reqs + install_extras,
  },
)
