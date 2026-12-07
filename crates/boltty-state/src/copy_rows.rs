//! Copy mode's rows from the session server: the `rows` owner request (masked, by line number, never moving the view
//! other clients share), read a page at a time as copy mode asks for them. The window and the attached terminal both
//! read through it.

use std::collections::BTreeMap;

use boltty_api::Client;
use boltty_core::CoreError;
use serde_json::{Value, json};

use crate::copy_mode::{Lines, Place, Row};

/// Rows one request asks for.
const PAGE: u64 = 512;

/// The pane's rows as the server last gave them.
pub struct Rows {
    pane: String,
    first: u64,
    next: u64,
    cursor: Option<Place>,
    cache: BTreeMap<u64, Row>,
    /// A request that failed with the server gone, for the caller to act on.
    pub lost: Option<CoreError>,
}

impl Rows {
    /// The rows of `pane` around its newest lines, to open copy mode on.
    pub fn open(client: &Client, pane: &str, screen_rows: usize) -> Result<Self, CoreError> {
        let mut rows = Self { pane: pane.to_owned(), first: 0, next: 0, cursor: None, cache: BTreeMap::new(), lost: None };
        rows.fetch(client, u64::MAX, 1)?;
        let from = rows.next.saturating_sub(screen_rows as u64);
        rows.fetch(client, from, screen_rows.clamp(1, PAGE as usize))?;
        Ok(rows)
    }

    /// The terminal's cursor, or the start of its newest line when it is hidden.
    pub fn cursor(&self) -> Place {
        self.cursor.unwrap_or(Place { line: self.next.saturating_sub(1), col: 0 })
    }

    pub fn next(&self) -> u64 {
        self.next
    }

    /// The pane changed: what was read may be stale, so it is read again as it is needed, starting with `top`'s
    /// `count` rows.
    pub fn refresh(&mut self, client: &Client, top: u64, count: usize) -> Result<(), CoreError> {
        self.cache.clear();
        self.fetch(client, top, count.clamp(1, PAGE as usize))
    }

    fn fetch(&mut self, client: &Client, from: u64, count: usize) -> Result<(), CoreError> {
        let reply = client.exchange(3, "rows", &json!({"tab_id": self.pane, "from": from.min(i64::MAX as u64), "count": count}))?;
        self.first = reply["first_kept"].as_u64().unwrap_or(0);
        self.next = reply["next"].as_u64().unwrap_or(self.first);
        self.cursor = reply["cursor"]["line"].as_u64().map(|line| Place {
            line,
            col: reply["cursor"]["col"].as_u64().unwrap_or(0) as usize,
        });
        let first = self.first;
        self.cache.retain(|line, _| *line >= first);
        for row in reply["rows"].as_array().into_iter().flatten() {
            let Some(line) = row["line"].as_u64() else { continue };
            let cells = row["cells"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|cell| cell.as_str().unwrap_or(" ").to_owned())
                .collect();
            self.cache.insert(line, Row { cells, wrapped: row["wrapped"] == Value::Bool(true) });
        }
        Ok(())
    }
}

/// [`Rows`] with the connection it reads through, as copy mode asks for rows.
pub struct Source<'a> {
    pub rows: &'a mut Rows,
    pub client: &'a Client,
}

impl Lines for Source<'_> {
    fn first(&self) -> u64 {
        self.rows.first
    }

    fn next(&self) -> u64 {
        self.rows.next
    }

    fn row(&mut self, line: u64) -> Option<Row> {
        if line < self.rows.first || line >= self.rows.next {
            return None;
        }
        if !self.rows.cache.contains_key(&line) && self.rows.lost.is_none() {
            // Reading on from a cached line goes on in that direction; a line on its own is read with what is around it.
            let from = if line > 0 && self.rows.cache.contains_key(&(line - 1)) {
                line
            } else if self.rows.cache.contains_key(&(line + 1)) {
                line.saturating_sub(PAGE - 1)
            } else {
                line.saturating_sub(PAGE / 2)
            }
            .max(self.rows.first);
            if let Err(error) = self.rows.fetch(self.client, from, PAGE as usize) {
                self.rows.lost = Some(error);
            }
        }
        self.rows.cache.get(&line).cloned()
    }
}
