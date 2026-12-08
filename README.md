# md_curation

Markdown curation toolkit split out from `doc_curation.md`.

Provides:
- `md_curation.file.MdFile` — Hugo-style TOML (`+++`) and YAML (`---`) frontmatter parsing/dumping, section splitting, metadata ordering.
- `md_curation.content_processor` — `section_helper`, `details`, `include`, `footnote`, `commentary`, `space_helper`, `stripper`, `ocr_helper`, `quote_helper`, `vp_helper`, `embed_helper`.
- `md_curation.library` — bulk Markdown tree operations (`apply_function`, `arrangement`, `combination`, `content_helper`, `metadata_helper`).
- `md_curation.utils` — `patterns`, `text_utils`, `bs_helper`.
