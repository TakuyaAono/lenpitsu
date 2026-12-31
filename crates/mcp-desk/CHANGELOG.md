# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and version numbers follow [Semantic Versioning](https://semver.org/).
Tags are `mcp-desk-v<version>`.

## [Unreleased]

- First implementation (extracted from Lenpitsu): handing calls to the UI thread (`Desk`, `Connection`), pipes and sockets for the same user only, HTTP on 127.0.0.1, the stdio relay, the list of connected AI apps, and the call log
- When the connection drops after sending, the annotation of the tool (`readOnlyHint`) decides whether to send again
