// SPDX-License-Identifier: MIT
use crate::{gallery, proof::Result, research};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const INVALID: &str = "Review one to four different public searches. Choose at most 12 pictures, 60 abstracts and 12 parallel workers in total.";

#[derive(Deserialize, Serialize, Copy, Clone, Debug, Hash, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Tool {
    Photos,
    Research,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    tool: Tool,
    query: String,
    count: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    id: String,
    workers: usize,
    jobs: Vec<Item>,
}

#[derive(Serialize, Debug)]
pub(super) struct Lane {
    pub index: usize,
    pub tool: Tool,
    pub query: String,
    pub count: usize,
    pub workers: usize,
}
impl Lane {
    fn capacity(&self) -> usize {
        match self.tool {
            Tool::Photos => self.count,
            Tool::Research => 2,
        }
    }
}
#[derive(Serialize, Debug)]
pub(super) struct Plan {
    pub schema: &'static str,
    pub id: String,
    pub requested: usize,
    pub workers: usize,
    pub jobs: Vec<Lane>,
}
impl Plan {
    pub fn compile(r: Request) -> Result<Self> {
        if !(1..=4).contains(&r.jobs.len())
            || r.workers > 12
            || r.id.len() != 32
            || !r
                .id
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(INVALID.into());
        }
        let mut seen = HashSet::new();
        let (mut pictures, mut sources) = (0, 0);
        let mut jobs = Vec::new();
        for (index, item) in r.jobs.into_iter().enumerate() {
            let Item { tool, query, count } = item;
            match tool {
                Tool::Photos => {
                    gallery::Request::for_read(&query, count, 1)?;
                    pictures += count;
                }
                Tool::Research => {
                    research::validate(&query, count)?;
                    sources += count;
                }
            }
            if pictures > 12 || sources > 60 || !seen.insert((tool, query.to_lowercase())) {
                return Err(INVALID.into());
            }
            jobs.push(Lane {
                index,
                tool,
                query,
                count,
                workers: 1,
            });
        }
        // Reserve one slot for each request before giving any a second.
        // With fewer slots than requests, returning a slot starts the next.
        let demand: usize = jobs.iter().map(Lane::capacity).sum();
        let workers = demand.min(if r.workers == 0 { 12 } else { r.workers });
        let mut extra = workers.saturating_sub(jobs.len());
        while extra > 0 {
            for lane in &mut jobs {
                if extra > 0 && lane.workers < lane.capacity() {
                    lane.workers += 1;
                    extra -= 1;
                }
            }
        }
        Ok(Self {
            schema: "public-reads.v1",
            id: r.id,
            requested: r.workers,
            workers,
            jobs,
        })
    }

    pub fn prompt(&self) -> String {
        let mut lines = vec![format!(
            "Run {} public search(es) with up to {} active worker(s)?",
            self.jobs.len(),
            self.workers
        )];
        for lane in &self.jobs {
            let description = match lane.tool {
                Tool::Photos => "picture(s) from Wikimedia Commons",
                Tool::Research => "abstract(s) from Crossref and OpenAlex",
            };
            lines.push(format!(
                "{}. “{}” · {} {} · {} worker(s)",
                lane.index + 1,
                lane.query,
                lane.count,
                description,
                lane.workers
            ));
        }
        lines.push("Each provider receives only its own topic, the search size and standard connection details. Public thumbnails and source records may be saved on this PC. No chat history, private files, cookies or model keys. No article links are followed.".to_owned());
        lines.push("Leave out private details. Allow these searches once?".to_owned());
        lines.join("\n\n")
    }
}
