# Changelog

All notable changes to `spatie-site-search` will be documented in this file.

## Unreleased

- Add typed configuration, framework, crawl-lock and remote task errors; managed crawls preserve their original errors.
- Replace `Error::Configuration` and `Error::Backend` with specific variants, and rename `Error::Database` to `Error::Framework`. Include a fallback when matching the non-exhaustive enum.
- Allow applications to disable the package's `site-search:crawl` registration through `Config::register_crawl_command`.
- Clone only the requested page of in-memory results, and keep result types with their presentation methods.
- Crawl rendered HTML with URL, selector, query-key and response-header exclusions.
- Persist named URL indexes with atomic refresh and database-ranked, limited queries.
- Add crawl/query CLI commands and disposable HTTP/database integration tests.
