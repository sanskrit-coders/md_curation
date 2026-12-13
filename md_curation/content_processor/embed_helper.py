"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core

set_audio_caption_from_filename = _core.embed_set_audio_caption_from_filename
remove_embeds = _core.embed_remove_embeds
