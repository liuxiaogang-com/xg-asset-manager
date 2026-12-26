use super::{Asset, Catalog, Facets, Page, Query};
use anyhow::{Result, ensure};
use rusqlite::{Connection, functions::FunctionFlags, params_from_iter, types::Value};

fn rgb(s: &str) -> Option<[i32; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.bytes().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let n = i32::from_str_radix(s, 16).ok()?;
    Some([n >> 16, (n >> 8) & 255, n & 255])
}

pub(super) fn register(conn: &Connection) -> Result<()> {
    conn.create_scalar_function(
        "near_color",
        4,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let Some([r, g, b]) = rgb(ctx.get_raw(0).as_str().unwrap_or("")) else {
                return Ok(false);
            };
            let dr = r - ctx.get::<i32>(1)?;
            let dg = g - ctx.get::<i32>(2)?;
            let db = b - ctx.get::<i32>(3)?;
            Ok(2 * dr * dr + 4 * dg * dg + 3 * db * db <= 18000)
        },
    )?;
    Ok(())
}

fn scope(libraries: &[i64], values: &mut Vec<Value>) -> String {
    if libraries.is_empty() {
        return "1".into();
    }
    values.extend(libraries.iter().copied().map(Value::Integer));
    format!("library_id IN ({})", vec!["?"; libraries.len()].join(","))
}

impl Query {
    fn conditions(&self) -> Result<(String, Vec<Value>)> {
        ensure!(
            self.text.len() <= 8192 && !self.text.contains('\0'),
            "Invalid search query"
        );
        let mut args = vec![Value::Integer(self.trashed as i64)];
        let mut filter = format!("trashed=? AND {}", scope(&self.libraries, &mut args));
        if self.favorites {
            filter.push_str(" AND favorite=1");
        }
        if self.untagged {
            filter.push_str(" AND tags='[]'");
        }
        if self.min_rating > 0 {
            filter.push_str(" AND rating>=?");
            args.push(self.min_rating.into());
        }
        if !self.kind.is_empty() {
            filter.push_str(" AND kind=?");
            args.push(self.kind.to_ascii_lowercase().into());
        }
        if !self.ext.is_empty() {
            filter.push_str(" AND ext=?");
            args.push(self.ext.trim_start_matches('.').to_ascii_lowercase().into());
        }
        for (category, term) in [("tag", &self.tag), ("folder", &self.folder)] {
            if !term.is_empty() {
                filter.push_str(
                    " AND id IN (SELECT asset_id FROM labels WHERE category=? AND value=?)",
                );
                args.push(category.to_owned().into());
                args.push(term.clone().into());
            }
        }
        if !self.color.is_empty() {
            let color = rgb(&self.color).ok_or_else(|| anyhow::anyhow!("Expected #RRGGBB"))?;
            filter.push_str(" AND near_color(color,?,?,?)");
            args.extend(color.map(Value::from));
        }
        if self.duplicates {
            // A grant limited to one library must not reveal matches in another.
            args.push(Value::Integer(self.trashed as i64));
            let within = scope(&self.libraries, &mut args);
            filter.push_str(&format!(
                " AND hash IN (SELECT hash FROM assets WHERE trashed=? AND {within}
                AND hash<>'' GROUP BY hash HAVING count(*)>1)"
            ));
        }
        let mut fts = Vec::new();
        for (i, part) in self.text.to_lowercase().split_whitespace().enumerate() {
            ensure!(i < 64, "Too many search terms");
            // Unquoted user input must never become FTS operators. Chinese words
            // shorter than three code points can't use the trigram index.
            if part.chars().count() >= 3 {
                fts.push(format!("\"{}\"", part.replace('"', "\"\"")));
            } else {
                filter.push_str(" AND instr(search,?)>0");
                args.push(part.to_owned().into());
            }
        }
        if !fts.is_empty() {
            filter.push_str(" AND id IN (SELECT rowid FROM words WHERE words MATCH ?)");
            args.push(fts.join(" AND ").into());
        }
        Ok((filter, args))
    }

    fn order_by(&self) -> String {
        let field = match self.sort.trim_start_matches('-') {
            "name" => "name COLLATE NOCASE",
            "modified" => "modified",
            "rating" => "rating",
            "size" => "size",
            "duration" => "duration",
            _ => "added",
        };
        let asc = field.starts_with("name") ^ self.sort.starts_with('-');
        let direction = if asc { "ASC" } else { "DESC" };
        let group = if self.duplicates { "hash, " } else { "" };
        format!("{group}{field} {direction}, id {direction}")
    }
}

impl Catalog {
    pub fn query(&self, q: &Query) -> Result<Page> {
        let (filter, mut args) = q.conditions()?;
        let mut conn = self.read()?;
        // Count and records must come from the same snapshot even during imports.
        let tx = conn.transaction()?;
        let total = tx
            .prepare_cached(&format!("SELECT count(*) FROM assets WHERE {filter}"))?
            .query_row(params_from_iter(&args), |row| row.get(0))?;
        let limit = if q.limit == 0 {
            200
        } else {
            q.limit.min(10_000)
        };
        args.push((limit as i64).into());
        args.push(i64::try_from(q.offset)?.into());
        let sql = format!(
            "SELECT * FROM assets WHERE {filter} ORDER BY {} LIMIT ? OFFSET ?",
            q.order_by()
        );
        let items = tx
            .prepare_cached(&sql)?
            .query_map(params_from_iter(&args), Asset::read)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Page { items, total })
    }

    pub fn facets(&self, libraries: &[i64]) -> Result<Facets> {
        let mut args = Vec::new();
        let filter = scope(libraries, &mut args);
        let mut conn = self.read()?;
        let tx = conn.transaction()?;
        let mut facets = tx
            .prepare_cached(&format!(
                "SELECT
            count(*) FILTER (WHERE trashed=0),
            count(*) FILTER (WHERE trashed=0 AND favorite=1),
            count(*) FILTER (WHERE trashed=1),
            count(*) FILTER (WHERE trashed=0 AND tags='[]')
            FROM assets WHERE {filter}"
            ))?
            .query_row(params_from_iter(&args), |row| {
                Ok(Facets {
                    all: row.get(0)?,
                    favorites: row.get(1)?,
                    trashed: row.get(2)?,
                    untagged: row.get(3)?,
                    ..Default::default()
                })
            })?;
        let mut stmt = tx.prepare_cached(&format!(
            "SELECT category,value,count(*) AS n FROM labels
            JOIN assets ON labels.asset_id=assets.id WHERE trashed=0 AND {filter}
            GROUP BY category,value ORDER BY n DESC,value"
        ))?;
        let mut rows = stmt.query(params_from_iter(&args))?;
        while let Some(row) = rows.next()? {
            let pair = (row.get(1)?, row.get(2)?);
            match row.get::<_, String>(0)?.as_str() {
                "tag" => facets.tags.push(pair),
                "folder" => facets.folders.push(pair),
                _ => unreachable!(),
            }
        }
        facets.folders.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        facets.kinds = tx
            .prepare_cached(&format!(
                "SELECT kind,count(*) FROM assets
            WHERE trashed=0 AND {filter} GROUP BY kind ORDER BY 2 DESC,kind"
            ))?
            .query_map(params_from_iter(&args), |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(facets)
    }
}
