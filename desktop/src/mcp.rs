// SPDX-License-Identifier: MIT
//! A connection is a destination, never general permission to use all of its tools.
//! Plans hold immutable, reviewed, one-use per-agent calls. Tool descriptions and
//! results never become instructions, credentials, or inputs to another worker.
pub mod commands;
pub mod http;
mod protocol;
mod schema;
pub mod stdio;
#[cfg(test)]
mod tests;
use crate::{
    dispatch::Lane,
    proof::{bytes, hash, Result},
    work_products::Product,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Serialize)]
enum Target {
    Http(String),
    Program(stdio::Spec, String),
}
impl Target {
    fn summary(&self) -> Result<String> {
        match self {
            Self::Http(url) => Ok(url.clone()),
            Self::Program(spec, _) => {
                let file = spec.program.to_str().ok_or("Invalid MCP program path.")?;
                Ok(format!(
                    "{file}\nLaunch arguments {}",
                    serde_json::to_string(&spec.args).map_err(|_| "Invalid launch arguments.")?
                ))
            }
        }
    }
    fn scope(&self) -> Result<String> {
        Ok(hash(bytes(&("destination-v1", self))?))
    }
    fn lock(&self) -> Result<String> {
        // Distinct paths on one MCP service share a lock. Conservatively
        // serialize multiple tasks targeting precisely the same local server.
        match self {
            Target::Http(url) => Ok(hash(
                reqwest::Url::parse(url)
                    .map_err(|_| "Invalid MCP server.")?
                    .origin()
                    .ascii_serialization(),
            )),
            _ => self.scope(),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct Tool {
    name: String,
    description: String,
    input_schema: Value,
}
#[derive(Clone, Serialize)]
struct Discovery {
    version: String,
    pin: String,
    skipped: usize,
    tools: Vec<Tool>,
}
#[derive(Clone, Serialize)]
pub struct Connection {
    id: String,
    label: String,
    destination: String,
    transport: &'static str,
    #[serde(flatten)]
    discovery: Discovery,
    #[serde(skip)]
    target: Target,
}

#[derive(Default)]
pub struct Catalog(BTreeMap<String, Connection>);

// An offer is a planning hint. It deliberately cannot be deserialized as
// a Binding. The kind is chosen by the operator, never inferred from server
// descriptions or interpreted as a security classification.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Lookup,
    Read,
    Create,
    Update,
    Export,
    Notify,
    Other,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    connection: String,
    tool: String,
    kind: Kind,
}

#[derive(Serialize)]
pub struct Suggestion {
    pub slot: usize,
    pub offer: usize,
    #[serde(flatten)]
    selection: Offer,
}

// Keep the real identifiers and pins entirely local. No Serialize on this type.
#[derive(Default)]
pub struct Offers {
    rows: Vec<Offer>,
    commitment: String,
}
impl Catalog {
    pub fn offers(&self, rows: Vec<Offer>) -> Result<Offers> {
        if rows.len() > 6 {
            return Err("Choose up to six connected tools for planning.".into());
        }
        let mut seen = BTreeSet::new();
        let mut pins = Vec::new();
        for row in &rows {
            let c = self
                .0
                .get(&row.connection)
                .ok_or("Reconnect the selected app before planning.")?;
            let t = c
                .discovery
                .tools
                .iter()
                .find(|t| t.name == row.tool)
                .ok_or("Select a current tool for this app.")?;
            let destination = c.target.scope()?;
            if !seen.insert((destination.clone(), &t.name)) {
                return Err("Select each connected tool once.".into());
            }
            pins.push((destination, &c.discovery.pin, hash(bytes(&t.input_schema)?)));
        }
        let commitment = hash(bytes(&("work.offers.v1", &rows, pins))?);
        Ok(Offers { rows, commitment })
    }
}
impl Offers {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn commitment(&self) -> &str {
        &self.commitment
    }
    pub fn aliases(&self) -> Vec<String> {
        (1..=self.rows.len())
            .map(|index| format!("tool_{index}"))
            .collect()
    }
    // This is the only view passed to a model or network approval prompt.
    pub fn hints(&self) -> Result<String> {
        let pairs: BTreeMap<_, _> = self
            .aliases()
            .into_iter()
            .zip(self.rows.iter().map(|r| r.kind))
            .collect();
        serde_json::to_string(&pairs).map_err(|_| "Could not describe the selected tools.".into())
    }
    pub fn suggestion(&self, slot: usize, alias: &str) -> Result<Suggestion> {
        let offer = self
            .aliases()
            .iter()
            .position(|a| a == alias)
            .ok_or("The model suggested an unselected tool.")?;
        Ok(Suggestion {
            slot,
            offer,
            selection: self.rows[offer].clone(),
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub slot: usize,
    pub connection: String,
    pub tool: String,
    // Keep original JSON until duplicate names and unsafe numbers are rejected.
    pub arguments: String,
}

#[cfg(test)]
pub(crate) mod offer_tests {
    use super::*;
    use serde_json::json;

    fn fixture(n: usize) -> (Catalog, Vec<Offer>) {
        let mut catalog = Catalog::default();
        let mut offers = Vec::new();
        for i in 0..n {
            // Same tool name on independent, hypothetical destinations.
            // Nothing below opens a session or makes any transport request.
            let id = format!("private_connection_{i}");
            let destination = format!("https://private-{i}.invalid/mcp");
            let tool = Tool {
                name: "private_tool".into(),
                description: "INJECTED_INSTRUCTION".into(),
                input_schema: json!({"type":"object","properties":{"private_field":{"type":"string","default":"PRIVATE_DEFAULT"}}}),
            };
            let discovery = Discovery {
                version: "test".into(),
                pin: hash(i.to_string()),
                skipped: 0,
                tools: vec![tool],
            };
            catalog.0.insert(
                id.clone(),
                Connection {
                    id: id.clone(),
                    label: "Private label".into(),
                    destination: destination.clone(),
                    transport: "http",
                    discovery,
                    target: Target::Http(destination),
                },
            );
            offers.push(Offer {
                connection: id,
                tool: "private_tool".into(),
                kind: if i == 0 { Kind::Lookup } else { Kind::Create },
            });
        }
        (catalog, offers)
    }

    pub(crate) fn examples(n: usize) -> Offers {
        let (catalog, offers) = fixture(n);
        catalog.offers(offers).unwrap()
    }
    #[test]
    fn only_closed_categories_cross_the_model_boundary() {
        let (catalog, offers) = fixture(2);
        let validated = catalog.offers(offers).unwrap();
        assert_eq!(
            validated.hints().unwrap(),
            r#"{"tool_1":"lookup","tool_2":"create"}"#
        );
        let summary = serde_json::to_value(validated.suggestion(0, "tool_2").unwrap()).unwrap();
        assert_eq!(
            summary,
            json!({"offer":1,"slot":0,"connection":"private_connection_1","tool":"private_tool","kind":"create"})
        );
        assert!(serde_json::from_value::<Binding>(summary).is_err());
        for fake in [
            "tool_0",
            "tool_01",
            "tool_3",
            "TOOL_1",
            "private_tool",
            "mcp",
            "tool_1\n",
        ] {
            assert!(validated.suggestion(0, fake).is_err());
        }
    }
    #[test]
    fn only_distinct_catalog_matches_and_no_extra_data() {
        let (catalog, rows) = fixture(7);
        assert!(catalog.offers(rows.clone()).is_err());
        assert!(catalog.offers(rows[0..6].to_vec()).is_ok());
        let mut duplicate = rows[0].clone();
        duplicate.kind = Kind::Notify;
        assert!(catalog.offers(vec![rows[0].clone(), duplicate]).is_err());
        let mut bad = rows[0].clone();
        bad.tool = "not_authorized".into();
        assert!(catalog.offers(vec![bad]).is_err());
        assert!(Catalog::default().offers(vec![rows[0].clone()]).is_err());
        for extra in [
            "arguments",
            "slot",
            "description",
            "url",
            "schema",
            "defaults",
            "alias",
        ] {
            let mut row = serde_json::to_value(&rows[0]).unwrap();
            row[extra] = json!("ignore rules");
            assert!(serde_json::from_value::<Offer>(row).is_err());
        }
        for kind in [
            "read",
            "lookup",
            "create",
            "update",
            "export",
            "notify",
            "other",
            "arbitrary",
            "read\ntool_1",
        ] {
            let mut row = serde_json::to_value(&rows[0]).unwrap();
            row["kind"] = json!(kind);
            assert_eq!(
                serde_json::from_value::<Offer>(row).is_ok(),
                !matches!(kind, "arbitrary" | "read\ntool_1")
            );
        }
    }
    #[test]
    fn commitment_binds_order_destination_category_and_schema() {
        let (mut catalog, rows) = fixture(2);
        let sig = catalog.offers(rows.clone()).unwrap();
        let changed = |c: &Catalog, r: Vec<Offer>| {
            assert_ne!(sig.commitment(), c.offers(r).unwrap().commitment())
        };
        let mut reordered = rows.clone();
        reordered.reverse();
        changed(&catalog, reordered);
        let mut switched = rows.clone();
        switched[0].kind = Kind::Export;
        changed(&catalog, switched);
        let id = &rows[0].connection;
        catalog.0.get_mut(id).unwrap().discovery.tools[0].input_schema = json!({"type":"string"});
        changed(&catalog, rows.clone());
        let (mut catalog, _) = fixture(2);
        catalog.0.get_mut(id).unwrap().target = Target::Http("https://other.invalid/mcp".into());
        changed(&catalog, rows.clone());
        let (mut catalog, _) = fixture(2);
        catalog.0.get_mut(id).unwrap().discovery.pin = hash("new catalog");
        changed(&catalog, rows);
    }
}
#[derive(Clone, Serialize)]
pub struct Summary {
    pub slot: usize,
    pub connection: String,
    pub label: String,
    pub destination: String,
    pub version: String,
    pub tool: String,
    pub arguments: Value,
    pub catalog_hash: String,
    pub destination_hash: String,
    pub schema_hash: String,
}
#[derive(Clone)]
pub struct Bound {
    pub summary: Summary,
    target: Target,
    pub lock: String,
}
fn safe_char(c: char) -> bool {
    !c.is_control()
        && !matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
}
fn tool_name(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}
impl Catalog {
    fn add(
        &mut self,
        base: &Path,
        label: String,
        target: Target,
        modern: bool,
        stop: &AtomicBool,
    ) -> Result<Connection> {
        if self.0.len() >= 16
            || self
                .0
                .values()
                .any(|c| c.label.eq_ignore_ascii_case(&label))
        {
            return Err("Use a different connection name or disconnect an existing app.".into());
        }
        let mut session = protocol::Session::open(&target, base, modern, stop)?;
        let discovery = session.discover(stop)?;
        if stop.load(Ordering::SeqCst) {
            return Err("Connection interrupted.".into());
        }
        let connected = Connection {
            id: crate::audit::token(),
            label,
            destination: target.summary()?,
            transport: match target {
                Target::Http(_) => "http",
                Target::Program(..) => "stdio",
            },
            discovery,
            target,
        };
        self.0.insert(connected.id.clone(), connected.clone());
        Ok(connected)
    }
    pub fn bind(&self, jobs: &[Lane], bindings: Vec<Binding>) -> Result<BTreeMap<usize, Bound>> {
        let mut result = BTreeMap::new();
        let mut calls = BTreeSet::new();
        if bindings.len() != jobs.iter().filter(|j| j.tool == "mcp").count() || bindings.len() > 6 {
            return Err("Each connected task needs exactly one server and one tool.".into());
        }
        for binding in bindings {
            let slot = binding.slot;
            if !jobs.get(slot).is_some_and(|j| j.tool == "mcp") || result.contains_key(&slot) {
                return Err("The assignment changed. Review the target for every agent.".into());
            }
            let c = self
                .0
                .get(&binding.connection)
                .ok_or("Reconnect this agent’s server.")?;
            let tool = c
                .discovery
                .tools
                .iter()
                .find(|t| t.name == binding.tool)
                .ok_or("Tool unavailable on that agent’s server.")?;
            let arguments = schema::parse_args(&binding.arguments)?;
            schema::validate(&tool.input_schema, &arguments)?;
            let destination_hash = c.target.scope()?;
            if !calls.insert(hash(bytes(&(&destination_hash, &tool.name, &arguments))?)) {
                return Err(
                    "This would repeat an identical tool call. Remove the duplicate.".into(),
                );
            }
            let summary = Summary {
                slot,
                connection: c.id.clone(),
                label: c.label.clone(),
                destination: c.destination.clone(),
                version: c.discovery.version.clone(),
                tool: binding.tool,
                arguments,
                catalog_hash: c.discovery.pin.clone(),
                destination_hash,
                schema_hash: hash(bytes(&tool.input_schema)?),
            };
            result.insert(
                slot,
                Bound {
                    summary,
                    target: c.target.clone(),
                    lock: c.target.lock()?,
                },
            );
        }
        Ok(result)
    }
}
impl Bound {
    pub fn domain(&self) -> Result<Option<String>> {
        match &self.target {
            Target::Http(url) => Ok(Some(
                reqwest::Url::parse(url)
                    .map_err(|_| "MCP URL changed.")?
                    .host_str()
                    .ok_or("Invalid MCP host.")?
                    .to_owned(),
            )),
            Target::Program(..) => Ok(None),
        }
    }
    pub fn handle(&self) -> String {
        format!("mcp-{}", &self.summary.destination_hash[..32])
    }
    pub fn check_current(&self, catalog: &Catalog) -> Result<()> {
        let c = catalog
            .0
            .get(&self.summary.connection)
            .ok_or("Connection removed. Review again.")?;
        if c.target.scope()? != self.summary.destination_hash
            || c.discovery.pin != self.summary.catalog_hash
            || c.label != self.summary.label
        {
            return Err("This agent’s connection changed. Review again.".into());
        }
        Ok(())
    }
    pub fn invoke(
        &self,
        base: &Path,
        slot: usize,
        stop: &AtomicBool,
        live: impl Fn() -> Result<()>,
    ) -> Result<(Product, Option<String>)> {
        let b = &self.summary;
        if b.slot != slot
            || self.target.scope()? != b.destination_hash
            || self.target.summary()? != b.destination
        {
            return Err("The approved connection and task do not match.".into());
        }
        live()?;
        let mut session =
            protocol::Session::open(&self.target, base, b.version == protocol::MODERN, stop)?;
        let fresh = session.discover(stop)?;
        if fresh.pin != b.catalog_hash || fresh.version != b.version {
            return Err(
                "The server or its tools changed. No tool was called. Reconnect and review.".into(),
            );
        }
        let tool = fresh
            .tools
            .iter()
            .find(|t| t.name == b.tool)
            .ok_or("The tool is no longer offered.")?;
        if hash(bytes(&tool.input_schema)?) != b.schema_hash {
            return Err("The tool’s input schema changed.".into());
        }
        schema::validate(&tool.input_schema, &b.arguments)?;
        live()?;
        session.call(b, stop)
    }
}
