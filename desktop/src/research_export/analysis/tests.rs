// SPDX-License-Identifier: MIT
//! Entirely synthetic records. The labels are noncontiguous source IDs so
//! citation tests cannot accidentally pass by reusing loop indexes.
use super::*;
fn source(id: usize, excerpt: &str) -> Source {
    Source {
        id,
        title: format!("Illustrative solar study {id}"),
        authors: "Test".into(),
        year: 2023,
        venue: "Fixture Journal".into(),
        doi: format!("10.1234/{id}"),
        url: format!("https://doi.org/10.1234/{id}"),
        provider: "Fixture".into(),
        kind: "abstract".into(),
        excerpt: excerpt.into(),
        digest: "a".repeat(64),
    }
}
fn brief(sources: Vec<Source>) -> Brief {
    Brief {
        topic: "solar energy".into(),
        date: "2026-12-01".into(),
        requested: 30,
        sources,
        findings: vec![],
        cautions: vec![],
    }
}
fn check(b: &Brief) {
    assert!(b.cautions.len() <= 4 && b.findings.len() <= 6);
    assert!(b.cautions.iter().all(|s| s.chars().count() <= 200));
    for f in &b.findings {
        assert!(f.title.chars().count() <= 70 && f.text.chars().count() <= 280);
        assert!((1..=5).contains(&f.citations.len()));
        for n in &f.citations {
            assert!(b.sources.iter().any(|s| s.id == *n));
        }
    }
}
const HIGH: &str =
    "Training increased reaction speed in adults compared with controls after 8 weeks.";
const LOW: &str =
    "Training decreased reaction speed in adults compared with controls after 8 weeks.";
#[test]
fn opposite_language_only_is_a_review_lead() {
    let mut b = brief(vec![source(9, HIGH), source(22, LOW)]);
    synthesize(&mut b);
    check(&b);
    let lead = b
        .findings
        .iter()
        .find(|f| f.title.contains("disagreement"))
        .unwrap();
    assert_eq!(lead.citations, [9, 22]);
    assert!(lead.text.contains("increased") && lead.text.contains("decreased"));
    assert!(b.cautions.iter().any(|s| s.contains("manual review")));
}
#[test]
fn different_scope_negation_hedging_or_fragment_never_create_a_conflict() {
    for other in [
        LOW.replace("adults", "adolescents"),
        LOW.replace("speed", "time"),
        LOW.replace("8", "10"),
        LOW.replace("decreased", "may have decreased"),
        LOW.replace("decreased", "was not decreased"),
        LOW.replace("controls", "placebo"),
        LOW.replace('.', "…"),
        LOW.replace("after 8 weeks", "after follow-up"),
        LOW.replace("decreased", "lower"),
        HIGH.into(),
    ] {
        let mut b = brief(vec![source(9, HIGH), source(22, &other)]);
        synthesize(&mut b);
        check(&b);
        assert!(
            !b.findings.iter().any(|f| f.title.contains("disagreement")),
            "{other}"
        );
    }
}
#[test]
fn metadata_alone_is_not_a_finding_about_article_results() {
    let mut row = source(19, HIGH);
    row.kind = "metadata".into();
    let mut b = brief(vec![row]);
    synthesize(&mut b);
    check(&b);
    assert_eq!(b.findings.len(), 1);
    assert!(!b.findings[0].text.contains("increased"));
    assert_eq!(b.findings[0].citations, [19]);
    assert!(b.cautions[0].contains("No usable"));
}
#[test]
fn study_counts_keep_distinct_citations_and_literal_year_ranges() {
    let mut one = source(
        11,
        "Solar energy projects yielded regional planning estimates.",
    );
    one.year = 2011;
    let two = source(29, "Regional planning depends on local energy systems.");
    let mut three = source(
        3,
        "Repeated regional planning, regional planning and regional planning.",
    );
    three.year = 0;
    let mut b = brief(vec![one, two, three]);
    synthesize(&mut b);
    check(&b);
    assert!(b.findings[0].text.contains("1 of the 3"));
    let year = b
        .findings
        .iter()
        .find(|s| s.title == "Publication years")
        .unwrap();
    assert_eq!(year.citations, [11, 29]);
    assert!(year.text.contains("2011") && year.text.contains("2023"));
    let phrase = b
        .findings
        .iter()
        .find(|s| s.title == "Recurring language")
        .unwrap();
    assert_eq!(phrase.citations, [11, 29, 3]);
    assert!(phrase.text.contains("3 of 3") && phrase.text.contains("regional planning"));
}
#[test]
fn literal_quotation_retains_non_english_negation_and_has_no_active_content() {
    let a = "Los resultados no mostraron una diferencia significativa.";
    let mut b = brief(vec![
        source(7, a),
        source(21, "These figures suggest a potential change…"),
        source(31, "<script>test dangerous content</script>."),
    ]);
    synthesize(&mut b);
    check(&b);
    assert!(b
        .findings
        .iter()
        .any(|s| s.text.contains(a) && s.citations == [7]));
    assert!(!b
        .findings
        .iter()
        .any(|s| s.text.contains("potential change") || s.text.contains("script")));
}
#[test]
fn deterministic_synthesis_handles_sixty_rows_and_long_names() {
    let mut b = brief(
        (1..=60)
            .map(|id| {
                let mut s = source(id, "Solar energy did not change in the reported baseline.");
                s.venue = "α".repeat(220);
                s
            })
            .collect(),
    );
    synthesize(&mut b);
    check(&b);
    let snapshot = b
        .findings
        .iter()
        .map(|x| x.text.clone())
        .collect::<Vec<_>>();
    synthesize(&mut b);
    check(&b);
    assert_eq!(
        snapshot,
        b.findings
            .iter()
            .map(|x| x.text.clone())
            .collect::<Vec<_>>()
    );
}
