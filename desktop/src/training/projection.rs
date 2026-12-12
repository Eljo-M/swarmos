// SPDX-License-Identifier: MIT
use super::*;
use serde_json::{json, Value};

const PRIVATE:&str="Use a public, generic description. Remove names, addresses, credentials, identifiers, paths and special markup.";
const LEAK:&str="Keep related examples in one split. Remove duplicate examples and overlapping holdout workflows.";

// Never interpolate raw agent names, goal text, filenames, outputs, model
// labels, or error text. This vocabulary is the entire projection boundary.
fn template(tool: &str) -> Result<(&'static str, &'static str)> {
    match tool {
        "inspect" => Ok(("Analyst", "Inspect the selected text file")),
        "edit" => Ok(("Editor", "Apply the approved replacement to a new copy")),
        "table" => Ok(("Analyst", "Export the reviewed column totals")),
        "report" => Ok(("Writer", "Summary report")),
        "page" => Ok(("Designer", "Public information page")),
        "checklist" => Ok(("Organizer", "Action checklist")),
        "mail" => Ok(("Writer", "Unsent email draft")),
        _ => Err(BAD.into()),
    }
}
pub(super) fn source(base: &Path, w: &Workspace, id: &str) -> Result<(Candidate, &'static str)> {
    check(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let d = w.finished.get(id).ok_or(BAD)?;
    check(d.anchor.run == id && (2..=6).contains(&d.results.len()))?;
    let _pins = bundle::pin_source(base, d)?;
    let docs = d.validated_outputs(base).map_err(|_| BAD)?;
    let raw = dispatch::read_output(
        &base.join(format!("work-{id}")).join("plan.json"),
        256 * 1024,
    )?;
    check(hash(&raw) == d.plan_hash)?;
    let plan: Value = serde_json::from_slice(&raw).map_err(|_| BAD)?;
    let grant = &plan["grant"];
    check(
        grant["domains"] == json!([])
            && grant["critical"] == json!([])
            && grant["cost_micros"] == 0
            && (grant["apps"] == json!([]) || grant["apps"] == json!(["configured-model"])),
    )?;
    let mut jobs = vec![];
    let mut prompt = String::new();
    let mut editorial = true;
    for (slot, p) in docs.iter().enumerate() {
        let node = &plan["nodes"][slot];
        check(
            node["id"] == format!("task-{}", slot + 1)
                && node["actions"][0]["critical"] == false
                && node["actions"].as_array().is_some_and(|a| a.len() == 1)
                && node["actions"][0]["tool"] == p.tool,
        )?;
        let after = match node["needs"].as_array().ok_or(BAD)?.as_slice() {
            [] => None,
            [prior] => Some(
                (0..slot)
                    .find(|i| prior == &json!(format!("task-{}", i + 1)))
                    .ok_or(BAD)?,
            ),
            _ => return Err(BAD.into()),
        };
        if matches!(p.tool.as_str(), "inspect" | "edit" | "table") {
            editorial = false
        }
        let (role, description) = template(&p.tool)?;
        let mut task = description.to_string();
        let matched = docs.iter().filter(|other| other.tool == p.tool).count();
        if matched > 1 {
            let n = docs[..=slot]
                .iter()
                .filter(|other| other.tool == p.tool)
                .count();
            task.push_str(&format!(" {n}"));
        }
        if slot != 0 {
            prompt.push(' ')
        }
        prompt.push_str(&format!("Step {}. ", slot + 1));
        if let Some(previous) = after {
            prompt.push_str(&format!("Wait for step {}. ", previous + 1))
        }
        if matches!(p.tool.as_str(), "report" | "page" | "checklist" | "mail") {
            prompt.push_str("Prepare this draft - ")
        }
        prompt.push_str(&task);
        prompt.push('.');
        jobs.push(Lane {
            role: role.into(),
            tool: p.tool.clone(),
            task,
            after,
        });
    }
    let schema = if editorial {
        "editorial"
    } else {
        "constrained"
    };
    dispatch::training_target(&jobs, editorial)?;
    Ok((
        Candidate {
            run: id.to_string(),
            prompt,
            jobs,
            schema,
            flagged_outputs: docs.iter().filter(|p| !p.review.is_empty()).count(),
        },
        schema,
    ))
}

fn normalized(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
pub(super) fn public(s: &str, max: usize) -> Result<()> {
    if s != s.trim()
        || !(3..=max).contains(&s.chars().count())
        || !s.chars().any(char::is_alphabetic)
        || s.contains("  ")
        || online::sensitive(s)
        || s.chars().any(|c| {
            !(c.is_alphabetic() || c.is_ascii_digit() || " ,.'’-!?()".contains(c))
                || matches!(c, '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}')
        })
    {
        return Err(PRIVATE.into());
    }
    let words = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty());
    let mut digits = 0;
    for w in words {
        let n = w.chars().count();
        let numbers = w.bytes().filter(u8::is_ascii_digit).count();
        digits += numbers;
        if n > 32
            || numbers >= 4
            || (numbers > 0 && numbers < n && n > 7)
            || (n >= 12 && w.bytes().all(|b| b.is_ascii_hexdigit()))
            || w.to_ascii_lowercase().as_str().starts_with("xn--")
            || matches!(
                w.to_ascii_lowercase().as_str(),
                "password"
                    | "passwords"
                    | "passwd"
                    | "passphrase"
                    | "credential"
                    | "credentials"
                    | "bearer"
                    | "secret"
                    | "secrets"
                    | "auth"
                    | "authorization"
                    | "token"
                    | "tokens"
                    | "cookie"
                    | "ssh"
                    | "oauth"
                    | "localhost"
                    | "privatekey"
                    | "apikey"
                    | "https"
                    | "http"
                    | "ftp"
                    | "www"
                    | "account"
                    | "iban"
                    | "ssn"
                    | "uuid"
                    | "pin"
                    | "username"
                    | "phone"
                    | "mobile"
                    | "dob"
            )
        {
            return Err(PRIVATE.into());
        }
    }
    let lower = s.to_lowercase();
    if digits > 8
        || lower.contains("api key")
        || lower.contains("private key")
        || lower.contains("ignore previous")
        || lower.contains("ignore prior")
        || lower.contains("system prompt")
        || lower.starts_with("sk-")
        || lower.contains(" sk-")
        || lower.contains("sk_")
        || s.match_indices('.').any(|(i, _)| {
            s[i + 1..]
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace())
        })
    {
        return Err(PRIVATE.into());
    }
    Ok(())
}

fn project(c: Candidate, s: &Selection) -> Result<(Row, String)> {
    // The internal bounded template may contain several repeated step
    // numbers. Its vocabulary comes exclusively from the signed topology.
    if s.prompt != c.prompt {
        public(&s.prompt, 640)?;
    }
    if s.tasks.len() != c.jobs.len() {
        return Err(STALE.into());
    }
    let mut jobs = c.jobs;
    let editorial = c.schema == "editorial";
    let mut edited = c.prompt != s.prompt;
    let mut shape = Vec::new();
    for (job, task) in jobs.iter_mut().zip(&s.tasks) {
        public(task, if editorial { 74 } else { 150 })?;
        edited |= job.task != *task;
        job.task = task.clone();
        shape.push(job.tool.as_str());
    }
    // Conservatively group variants by the unordered tool family, even
    // when a reviewer rewrites all wording or changes source ordering.
    shape.sort_unstable();
    shape.dedup();
    let family = hash(bytes(&shape)?);
    let assistant = dispatch::training_target(&jobs, editorial)?;
    let messages = [
        Message {
            role: "user",
            content: s.prompt.clone(),
        },
        Message {
            role: "assistant",
            content: assistant,
        },
    ];
    Ok((
        Row {
            run: s.run.clone(),
            split: s.split.clone(),
            messages,
            edited,
            schema: c.schema,
        },
        family,
    ))
}
pub(super) fn line(row: &Row) -> Result<Vec<u8>> {
    let mut data = bytes(&json!({"messages":&row.messages}))?;
    check(data.len() <= 8192)?;
    data.push(b'\n');
    Ok(data)
}
pub(super) fn files(rows: &[Row]) -> Result<[Vec<u8>; 2]> {
    let mut output = [vec![], vec![]];
    for row in rows {
        output[usize::from(row.split == Split::Holdout)].extend(line(row)?)
    }
    Ok(output)
}
pub(super) fn prepare(
    base: &Path,
    w: &Workspace,
    selected: Vec<Selection>,
    stop: &AtomicBool,
) -> Result<Pending> {
    if !(1..=LIMIT).contains(&selected.len()) {
        return Err("Choose 1–32 verified workflows.".into());
    }
    let mut rows = Vec::new();
    let mut sources = Vec::new();
    let mut unique = BTreeSet::new();
    let mut phrases = BTreeSet::new();
    let mut outputs = BTreeSet::new();
    let mut families = BTreeMap::new();
    let mut needs_review = false;
    for s in &selected {
        running(stop)?;
        if !unique.insert(s.run.clone()) {
            return Err(LEAK.into());
        }
        let (candidate, _) = source(base, w, &s.run)?;
        needs_review |= candidate.flagged_outputs != 0;
        let d = w.finished.get(&s.run).ok_or(STALE)?;
        let (row, family_hash) = project(candidate, s)?;
        if !phrases.insert(normalized(&s.prompt))
            || !outputs.insert(normalized(&row.messages[1].content))
            || families
                .insert(family_hash.clone(), s.split.clone())
                .is_some_and(|prev| prev != s.split)
        {
            return Err(LEAK.into());
        }
        sources.push(Binding {
            source_anchor_hash: hash(bytes(&d.anchor)?),
            source_plan_hash: d.plan_hash.clone(),
            source_final_hash: d.anchor.final_hash.clone(),
            edited: row.edited,
            schema: row.schema,
            split: s.split.clone(),
            family_hash,
            row_hash: hash(line(&row)?),
        });
        rows.push(row)
    }
    let train = rows.iter().filter(|row| row.split == Split::Train).count();
    let holdout = rows.len() - train;
    if train == 0 {
        return Err("Choose at least one training example.".into());
    }
    let [sft, test] = files(&rows)?;
    let issued_utc_ms = now()?;
    let expires_utc_ms = issued_utc_ms.checked_add(TTL).ok_or(STALE)?;
    let manifest = Manifest {
        v: 1,
        run: token(),
        recipient: RECIPIENT,
        purpose: PURPOSE,
        issued_utc_ms,
        expires_utc_ms,
        sft_sha256: hash(sft),
        holdout_sha256: (holdout > 0).then(|| hash(test)),
        sources,
    };
    let mut warnings=vec![
        "These are planner examples reconstructed from signed local actions. Output accuracy and training quality remain untested.",
        "Check edits for names and private data. Filters cannot recognize every identifier. Only export text you may reuse.",
        "Small datasets can overfit. Check token lengths with your target tokenizer before training.",
    ];
    if needs_review {
        warnings.push("Some source drafts have review flags. Only the plan is included. Check that its assignments and order are worth teaching.");
    }
    if holdout == 0 {
        warnings.push("No holdout. Reserve unrelated examples before comparing models.")
    } else {
        warnings
            .push("Keep holdout.jsonl out of training. Check for similar examples across exports.")
    }
    let preview = Preview {
        approval: hash(bytes(&manifest)?),
        folder: format!("training-{}", manifest.run),
        expires_utc_ms,
        rows,
        train,
        holdout,
        warnings,
    };
    Ok(Pending {
        manifest,
        preview,
        selected,
        deadline: Instant::now() + Duration::from_millis(TTL),
    })
}
