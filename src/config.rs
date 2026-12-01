use globset::{Glob, GlobMatcher};
use scraper::Selector;
use url::Url;

use crate::{Error, Result};

/// Rules for crawling and indexing one origin and path subtree.
///
/// URL exclusions match the encoded URL path, not its query string. Indexing
/// exclusions do not prevent link discovery. Query parameters are preserved in
/// stored URLs; fragments are removed. Only HTTP(S) URLs without credentials work.
#[derive(Clone, Debug)]
#[must_use]
pub struct SearchConfig {
    pub(crate) base: Url,
    pub(crate) ignored_urls: Vec<GlobMatcher>,
    pub(crate) blocked_urls: Vec<GlobMatcher>,
    pub(crate) selectors: Vec<Selector>,
    pub(crate) headers: Vec<String>,
    pub(crate) query_keys: Vec<String>,
    pub(crate) query_prefixes: Vec<String>,
    pub(crate) title_suffixes: Vec<String>,
}

impl SearchConfig {
    /// Configure a site. Defaults omit script/style/template/nav/footer and
    /// `[data-no-index]` text, the `site-search-do-not-index` response header,
    /// and URLs with a decoded `page` or `utm_*` query key from the index.
    /// Standard robots noindex directives are honored independently.
    ///
    /// # Errors
    /// Returns [`Error::Url`] for malformed URLs or [`Error::InvalidSiteUrl`]
    /// for unsupported schemes, missing hosts or embedded credentials.
    pub fn new(base_url: &str) -> Result<Self> {
        let mut base = Url::parse(base_url)?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
        {
            return Err(Error::InvalidSiteUrl);
        }
        base.set_fragment(None);
        Self {
            base,
            ignored_urls: Vec::new(),
            blocked_urls: Vec::new(),
            selectors: Vec::new(),
            headers: vec!["site-search-do-not-index".into()],
            query_keys: vec!["page".into()],
            query_prefixes: vec!["utm_".into()],
            title_suffixes: Vec::new(),
        }
        .ignore_selectors([
            "script",
            "style",
            "template",
            "nav",
            "footer",
            "[data-no-index]",
        ])
    }

    /// Add path globs whose content is ignored, while their links are followed.
    ///
    /// # Errors
    /// Returns [`Error::Glob`] if a pattern is invalid.
    pub fn ignore_urls(
        mut self,
        patterns: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self> {
        for pattern in patterns {
            self.ignored_urls.push(compile_glob(pattern.as_ref())?);
        }
        Ok(self)
    }

    /// Add path globs that must not be requested or followed, including redirects.
    ///
    /// # Errors
    /// Returns [`Error::Glob`] if a pattern is invalid.
    pub fn do_not_crawl(
        mut self,
        patterns: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self> {
        for pattern in patterns {
            self.blocked_urls.push(compile_glob(pattern.as_ref())?);
        }
        Ok(self)
    }

    /// Add CSS selectors whose entire subtrees are excluded from searchable text.
    ///
    /// # Errors
    /// Returns [`Error::Selector`] with the invalid selector and parser diagnostic.
    pub fn ignore_selectors(
        mut self,
        selectors: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self> {
        for selector in selectors {
            self.selectors
                .push(
                    Selector::parse(selector.as_ref()).map_err(|error| Error::Selector {
                        selector: selector.as_ref().to_owned(),
                        message: error.to_string(),
                    })?,
                );
        }
        Ok(self)
    }

    /// Add case-insensitive response header names. Presence, even an empty value,
    /// suppresses indexing but not link discovery.
    ///
    /// # Errors
    /// Returns [`Error::InvalidHeader`] if a name is empty or contains invalid bytes.
    pub fn no_index_headers(
        mut self,
        headers: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self> {
        for header in headers {
            let header = header.as_ref();
            if header.is_empty()
                || !header
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            {
                return Err(Error::InvalidHeader(header.to_owned()));
            }
            self.headers.push(header.to_ascii_lowercase());
        }
        Ok(self)
    }

    /// Add decoded, case-insensitive query keys that suppress indexing.
    pub fn exclude_query_keys(mut self, keys: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.query_keys
            .extend(keys.into_iter().map(|k| k.into().to_lowercase()));
        self
    }

    /// Add decoded, case-insensitive query-key prefixes that suppress indexing.
    pub fn exclude_query_prefixes(
        mut self,
        prefixes: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.query_prefixes
            .extend(prefixes.into_iter().map(|k| k.into().to_lowercase()));
        self
    }

    /// Remove matching branding suffixes from titles before indexing.
    pub fn strip_title_suffixes(
        mut self,
        suffixes: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.title_suffixes
            .extend(suffixes.into_iter().map(Into::into));
        self
    }

    pub(crate) fn should_crawl(&self, url: &Url) -> bool {
        let root = self.base.path().trim_end_matches('/');
        url.origin() == self.base.origin()
            && url.username().is_empty()
            && url.password().is_none()
            && (root.is_empty()
                || url.path() == root
                || url
                    .path()
                    .strip_prefix(root)
                    .is_some_and(|p| p.starts_with('/')))
            && !self.blocked_urls.iter().any(|p| p.is_match(url.path()))
    }

    pub(crate) fn should_index(&self, url: &Url) -> bool {
        self.should_crawl(url)
            && !self.ignored_urls.iter().any(|p| p.is_match(url.path()))
            && !url.query_pairs().any(|(key, _)| {
                let key = key.to_lowercase();
                self.query_keys.contains(&key)
                    || self
                        .query_prefixes
                        .iter()
                        .any(|prefix| key.starts_with(prefix))
            })
    }
}

fn compile_glob(pattern: &str) -> Result<GlobMatcher> {
    Ok(Glob::new(pattern)?.compile_matcher())
}
