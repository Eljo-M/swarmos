// SPDX-License-Identifier: MIT
//! Match a model's proposed team to the operations supported by a checked
//! calculation. Neither the model nor display text supplies numerical inputs.
use crate::chat::Agent;

pub struct Job {
    role: &'static str,
    task: String,
    keywords: &'static [&'static str],
    pub result: String,
    required: bool,
}
impl Job {
    fn new(
        role: &'static str,
        task: String,
        result: String,
        keywords: &'static [&'static str],
        required: bool,
    ) -> Self {
        Job {
            role,
            task,
            result,
            keywords,
            required,
        }
    }
    fn score(&self, agent: &Agent) -> usize {
        let words = agent.task.to_ascii_lowercase();
        self.keywords
            .iter()
            .filter(|word| words.contains(**word))
            .count()
            * 2
            + usize::from(agent.role == self.role)
    }
}

/// Used only when the bounded whole-request parser recognized the request.
/// A full typed task is needed for each worker, including exact user-set counts.
pub fn choices(goal: &str, columns: Option<&[[String; 4]]>, checked: Option<&str>) -> Vec<Job> {
    let Some(answer) = checked else { return vec![] };
    let normalized = goal
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    if let Some(data) = columns {
        let Some((_, rest)) = normalized.split_once(" in column ") else {
            return vec![];
        };
        let key = rest
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .unwrap_or_default();
        let Some([col, blank, numeric, total]) = data.iter().find(|row| row[0] == key) else {
            return vec![];
        };
        let mut work = vec![
            Job::new(
                "Auditor",
                format!("Check missing values in column {col}"),
                format!("Column {col} · blank values: {blank}."),
                &["blank", "missing", "empty"],
                normalized.contains("blank"),
            ),
            Job::new(
                "Analyst",
                format!("Count numeric values in column {col}"),
                format!("Column {col} · numeric values: {numeric}."),
                &["numeric", "number", "count"],
                normalized.contains("numeric"),
            ),
            Job::new(
                "Editor",
                format!("Check the final wording for column {col}"),
                answer.to_owned(),
                &["sentence", "word", "draft", "answer", "write"],
                false,
            ),
        ];
        if total.is_empty() {
            work.push(Job::new(
                "Auditor",
                format!("Check whether column {col} can be summed"),
                format!("Column {col} has no verified sum. A missing sum is not zero."),
                &["sum", "total", "check"],
                false,
            ))
        } else {
            work.push(Job::new(
                "Analyst",
                format!("Report the exact sum for column {col}"),
                format!("Column {col} · sum: {total}."),
                &["sum", "total", "exact"],
                normalized.contains("sum"),
            ));
            if let (Ok(n), Ok(b)) = (numeric.parse::<u32>(), blank.parse::<u32>()) {
                work.push(Job::new(
                    "Auditor",
                    format!("Reconcile classified rows in column {col}"),
                    format!("Column {col} · {n} numeric + {b} blank = {} rows.", n + b),
                    &["reconcile", "check", "rows"],
                    false,
                ));
            }
        }
        return work;
    }
    // Only a validated itemized cost calculation has this exact summary.
    if let Some((details, total)) = answer.split_once(". The total is ") {
        return vec![
            Job::new(
                "Analyst",
                "Calculate the purchase total".into(),
                format!("The total is {total}"),
                &["total", "compute", "calculate"],
                true,
            ),
            Job::new(
                "Auditor",
                "Check each item subtotal".into(),
                format!("{details}."),
                &["check", "review", "audit", "subtotal", "arithmetic"],
                true,
            ),
            Job::new(
                "Editor",
                "Prepare the checked cost summary".into(),
                answer.to_owned(),
                &["summary", "sentence", "write"],
                false,
            ),
            Job::new(
                "Auditor",
                "Check the currency and calculation scope".into(),
                "Amounts use the stated dollar prices. Only the listed items are included.".into(),
                &["price", "currency", "scope"],
                false,
            ),
        ];
    }
    vec![]
}

/// For short plans reserve capacity for every requested quantity before
/// allocating optional checks. Choose the closest unused operation per proposal.
pub fn assign(team: &mut [Agent], mut options: Vec<Job>) -> Vec<String> {
    if options.len() < team.len() || team.is_empty() {
        return vec![];
    }
    let mut results = Vec::new();
    let count = team.len();
    for (i, agent) in team.iter_mut().enumerate() {
        let must = options.iter().filter(|j| j.required).count() >= count - i;
        let (index, _) = options
            .iter()
            .enumerate()
            .filter(|(_, j)| !must || j.required)
            .max_by_key(|(idx, j)| (j.score(agent), j.required, usize::MAX - idx))
            .expect("one task per agent");
        let job = options.remove(index);
        agent.role = job.role.to_owned();
        agent.task = job.task;
        results.push(job.result);
    }
    results
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_matching_preserves_requested_coverage_and_quantity() {
        let rows = [
            ["1", "0", "0", ""].map(String::from),
            ["2", "1", "2", "0.30"].map(String::from),
        ];
        let goal="In one sentence tell me how many rows have a blank value in column 2, and report the sum exactly.";
        let answer = crate::grounding::answer(goal, Some(&rows)).unwrap();
        for n in 0..=4 {
            let mut team: Vec<Agent> = (0..n)
                .map(|i| Agent {
                    role: "Translator".into(),
                    task: if i == 0 {
                        "report the sum exactly".into()
                    } else {
                        "write one sentence".into()
                    },
                    output: String::new(),
                    draft: None,
                })
                .collect();
            let results = assign(&mut team, choices(goal, Some(&rows), Some(&answer)));
            assert_eq!(n, results.len());
            if n > 0 {
                assert!(results[0].contains("0.30"));
            }
            if n >= 2 {
                assert!(results.iter().any(|r| r.contains("blank values: 1")));
            }
            assert!(team.iter().all(|a| a.role != "Translator"));
            assert_eq!(
                team.iter()
                    .map(|a| &a.task)
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                n
            );
        }
        assert!(choices(goal, Some(&rows), None).is_empty());
        assert!(choices("Describe a cloudy day", None, None).is_empty());
    }
}
