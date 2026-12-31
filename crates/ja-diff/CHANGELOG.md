# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and version numbers follow [Semantic Versioning](https://semver.org/).
Tags are `ja-diff-v<version>`.

## [Unreleased]

- Changes no longer split in the middle of an English word (long words and words with an apostrophe are also kept whole)
- Added `diff_by`, where the number of characters for widening to phrases can be chosen (0 for text of continuous Chinese characters, such as Chinese)

- First implementation: `diff` (diff by grapheme cluster, grouping to roughly phrase level, detection of rewrites)
- Fixed: when a change was widened to a phrase it could run into the next change, so that the ranges of `Hunk` disagreed between the two texts or overlapped
