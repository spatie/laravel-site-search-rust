use crate::{Document, drivers::tokens};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A ranked page hit. IDs are stable hashes, not application model IDs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// Stable index/URL key.
    pub id: String,
    /// Extracted page and application metadata.
    #[serde(flatten)]
    pub document: Document,
    /// Higher values rank first.
    pub score: f64,
}

impl std::ops::Deref for Hit {
    type Target = Document;
    fn deref(&self) -> &Self::Target {
        &self.document
    }
}

/// Ranked results and pagination metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchResults {
    /// The selected result window.
    pub hits: Vec<Hit>,
    /// Number of matching pages before pagination.
    pub total_count: usize,
    /// Requested maximum number of hits.
    pub limit: usize,
    /// Requested number of skipped hits.
    pub offset: usize,
}

impl Hit {
    /// Page title, falling back to the first H1 when no title exists.
    pub fn title(&self) -> Option<&str> {
        (!self.document.title.is_empty())
            .then_some(self.document.title.as_str())
            .or(self.h1.as_deref())
    }

    /// Longest non-empty body, description or heading, as plain text.
    pub fn snippet(&self) -> Option<&str> {
        [
            Some(self.content.as_str()),
            self.description.as_deref(),
            self.h1.as_deref(),
        ]
        .into_iter()
        .flatten()
        .filter(|text| !text.is_empty())
        .max_by_key(|text| text.len())
    }

    /// Link to the first heading section containing a query prefix, falling back
    /// to the page URL. Existing fragments are replaced only for a matched anchor.
    pub fn url_with_anchor(&self, query: &str) -> String {
        let terms: BTreeSet<_> = tokens(query).collect();
        let anchor = self
            .entries
            .iter()
            .find(|entry| tokens(&entry.text).any(|token| matches_query(&token, &terms)))
            .and_then(|entry| entry.anchor.as_deref())
            .filter(|anchor| !anchor.is_empty());
        match anchor {
            Some(anchor) => format!(
                "{}#{anchor}",
                self.url.split('#').next().unwrap_or(&self.url)
            ),
            None => self.url.clone(),
        }
    }

    /// A bounded, HTML-escaped snippet centered on the first matched word.
    /// Only package-generated `<em>` tags are returned as markup.
    pub fn highlighted_snippet(&self, query: &str, max_words: usize) -> Option<String> {
        if max_words == 0 {
            return None;
        }
        let text = self.snippet()?;
        let terms: BTreeSet<_> = tokens(query).collect();
        let words: Vec<_> = text.split_whitespace().collect();
        let matched = words
            .iter()
            .position(|word| tokens(word).any(|token| matches_query(&token, &terms)))
            .unwrap_or(0);
        let start = matched.saturating_sub(max_words / 2);
        let end = start.saturating_add(max_words).min(words.len());
        let mut snippet = String::new();
        if start > 0 {
            snippet.push_str("… ");
        }
        for (index, word) in words[start..end].iter().enumerate() {
            if index > 0 {
                snippet.push(' ');
            }
            for piece in word.split_inclusive(|character: char| !character.is_alphanumeric()) {
                let token_end = piece
                    .char_indices()
                    .find(|(_, c)| !c.is_alphanumeric())
                    .map_or(piece.len(), |(i, _)| i);
                let (token, suffix) = piece.split_at(token_end);
                let matched = matches_query(&token.to_lowercase(), &terms);
                if matched {
                    snippet.push_str("<em>");
                }
                escape(token, &mut snippet);
                if matched {
                    snippet.push_str("</em>");
                }
                escape(suffix, &mut snippet);
            }
        }
        if end < words.len() {
            snippet.push_str(" …");
        }
        Some(snippet)
    }
}

fn matches_query(token: &str, terms: &BTreeSet<String>) -> bool {
    terms.iter().any(|term| token.starts_with(term))
}

fn escape(text: &str, output: &mut String) {
    for character in text.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            _ => output.push(character),
        }
    }
}
