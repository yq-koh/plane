//! Cursor pagination matching Plane's `OffsetPaginator` and response envelope.
//!
//! The cursor is the string `value:offset:is_prev` (e.g. `100:0:0`), where
//! `value` is the page limit and `offset` is the zero-based page number.

use serde::Serialize;

const DEFAULT_PER_PAGE: usize = 1000;
const MAX_PER_PAGE: usize = 1000;

/// A parsed pagination cursor.
#[derive(Debug, Clone, Copy)]
pub struct Cursor {
    pub value: i64,
    pub offset: i64,
    pub is_prev: bool,
}

impl Cursor {
    pub fn new(value: i64, offset: i64, is_prev: bool) -> Cursor {
        Cursor {
            value,
            offset,
            is_prev,
        }
    }

    /// Parse a `value:offset:is_prev` cursor string.
    pub fn from_string(s: &str) -> Result<Cursor, &'static str> {
        let bits: Vec<&str> = s.split(':').collect();
        if bits.len() != 3 {
            return Err("Cursor must be in the format 'value:offset:is_prev'");
        }
        let value: i64 = bits[0]
            .parse::<f64>()
            .map_err(|_| "Invalid cursor parameter.")? as i64;
        let offset: i64 = bits[1].parse().map_err(|_| "Invalid cursor parameter.")?;
        let is_prev: i64 = bits[2].parse().map_err(|_| "Invalid cursor parameter.")?;
        Ok(Cursor {
            value,
            offset,
            is_prev: is_prev != 0,
        })
    }
}

impl std::fmt::Display for Cursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.value, self.offset, self.is_prev as i64)
    }
}

/// The paginated response envelope, field-for-field identical to
/// `BasePaginator.paginate`.
#[derive(Serialize)]
pub struct Paginated<T: Serialize> {
    pub grouped_by: Option<String>,
    pub sub_grouped_by: Option<String>,
    pub total_count: usize,
    pub next_cursor: String,
    pub prev_cursor: String,
    pub next_page_results: bool,
    pub prev_page_results: bool,
    pub count: usize,
    pub total_pages: usize,
    pub total_results: usize,
    pub extra_stats: Option<serde_json::Value>,
    pub results: Vec<T>,
}

/// Resolve the effective `per_page`, clamped to the configured maximum.
pub fn per_page_from(raw: Option<&str>) -> Result<usize, &'static str> {
    match raw {
        None => Ok(DEFAULT_PER_PAGE),
        Some(s) => {
            let n: usize = s.parse().map_err(|_| "Invalid per_page parameter.")?;
            if n > MAX_PER_PAGE {
                return Err("Invalid per_page value. Cannot exceed 1000.");
            }
            Ok(n)
        }
    }
}

/// Paginate an already-materialized, ordered collection.
///
/// Replicates `OffsetPaginator.get_result`: page = `cursor.offset`,
/// slice `[page*limit .. page*limit + limit]`, and derive next/prev cursors.
pub fn paginate<T: Serialize + Clone>(
    items: &[T],
    per_page: usize,
    cursor: Cursor,
) -> Paginated<T> {
    let limit = per_page.max(1);
    let page = cursor.offset.max(0) as usize;
    let offset = page * limit;
    let total = items.len();

    let end = (offset + limit).min(total);
    let page_items: Vec<T> = if offset < total {
        items[offset..end].to_vec()
    } else {
        Vec::new()
    };

    // `page_results.count() > limit` in Django: there exists a row beyond this
    // page, i.e. the next page would be non-empty.
    let has_next = total > offset + limit;
    let next_cursor = Cursor::new(limit as i64, page as i64 + 1, false);
    let prev_cursor = Cursor::new(limit as i64, page as i64 - 1, true);
    let total_pages = total.div_ceil(limit);

    Paginated {
        grouped_by: None,
        sub_grouped_by: None,
        total_count: total,
        next_cursor: next_cursor.to_string(),
        prev_cursor: prev_cursor.to_string(),
        next_page_results: has_next,
        prev_page_results: page > 0,
        count: page_items.len(),
        total_pages,
        total_results: total,
        extra_stats: None,
        results: page_items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trips() {
        let c = Cursor::from_string("100:0:0").unwrap();
        assert_eq!(c.value, 100);
        assert_eq!(c.offset, 0);
        assert!(!c.is_prev);
        assert_eq!(c.to_string(), "100:0:0");
        assert_eq!(Cursor::new(50, 2, true).to_string(), "50:2:1");
    }

    #[test]
    fn first_page_reports_next_when_more_remain() {
        let items: Vec<i64> = (0..25).collect();
        let p = paginate(&items, 10, Cursor::new(10, 0, false));
        assert_eq!(p.count, 10);
        assert_eq!(p.results, (0..10).collect::<Vec<_>>());
        assert_eq!(p.total_count, 25);
        assert_eq!(p.total_pages, 3);
        assert!(p.next_page_results);
        assert!(!p.prev_page_results);
        assert_eq!(p.next_cursor, "10:1:0");
        assert_eq!(p.prev_cursor, "10:-1:1");
    }

    #[test]
    fn last_page_has_no_next() {
        let items: Vec<i64> = (0..25).collect();
        let p = paginate(&items, 10, Cursor::new(10, 2, false));
        assert_eq!(p.results, vec![20, 21, 22, 23, 24]);
        assert_eq!(p.count, 5);
        assert!(!p.next_page_results);
        assert!(p.prev_page_results);
    }

    #[test]
    fn per_page_validation() {
        assert_eq!(per_page_from(None).unwrap(), DEFAULT_PER_PAGE);
        assert_eq!(per_page_from(Some("50")).unwrap(), 50);
        assert!(per_page_from(Some("9999")).is_err());
        assert!(per_page_from(Some("abc")).is_err());
    }
}
