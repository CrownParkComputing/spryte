// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The compatibility table, rendered from what was measured.
//!
//! Authority: SCOPE.md, C7; docs/compatibility.md, "The library" and "What
//! working means for a title".
//!
//! The table is generated. A cell is filled from a measurement record or it
//! is left saying that nothing was measured; nothing in it is written by
//! hand, and nothing in it is an expectation. The detail under the table
//! names the evidence each verdict rests on.

use crate::catalog::Catalog;
use crate::record::{Outcome, RunFacts, TitleRecord, Verdict};

/// The header row and the separator under it.
const HEADER: &str = "| Title | Dump | BIOS | Boots | Runs | Matches | Optimised | Notes |\n|---|---|---|---|---|---|---|---|";

/// Render the table and the measured detail beneath it.
pub fn render(catalog: &Catalog, records: &[TitleRecord]) -> String {
    let mut out = String::new();
    out.push_str(HEADER);
    out.push('\n');
    for title in &catalog.titles {
        let record = records.iter().find(|record| record.title == title.name);
        out.push_str(&row(
            &title.name,
            &title.dumps.join(", "),
            &title.bios,
            record,
            &title.notes,
        ));
        out.push('\n');
    }
    // A measurement for a title the list does not carry is still evidence;
    // it is shown rather than dropped.
    for record in records {
        if catalog.title(&record.title).is_none() {
            out.push_str(&row(
                &record.title,
                "",
                "",
                Some(record),
                "not in the acceptance list",
            ));
            out.push('\n');
        }
    }

    out.push_str("\n### Measured detail\n");
    let mut measured: Vec<&TitleRecord> = records.iter().collect();
    measured.sort_by(|left, right| left.title.cmp(&right.title));
    if measured.is_empty() {
        out.push_str("\nNothing has been measured yet.\n");
        return out;
    }
    for record in measured {
        out.push_str(&format!("\n#### {}\n\n", record.title));
        for (name, outcome) in [
            ("boots", &record.boots),
            ("runs", &record.runs),
            ("matches", &record.matches),
            ("optimised", &record.optimised),
        ] {
            out.push_str(&format!(
                "- {name}: {} — {}\n",
                outcome.verdict.as_str(),
                outcome.reason
            ));
            for evidence in &outcome.evidence {
                out.push_str(&format!("  - evidence: `{evidence}`\n"));
            }
        }
        if let Some(run) = &record.original {
            out.push_str(&format!("- original profile: {}\n", run_facts(run)));
        }
        if let Some(run) = &record.optimised_run {
            out.push_str(&format!("- optimised profile: {}\n", run_facts(run)));
        }
        if let Some(difference) = &record.difference {
            out.push_str(&format!("- difference: {}\n", difference_facts(difference)));
        }
    }
    out
}

/// One row of the table.
fn row(title: &str, dumps: &str, bios: &str, record: Option<&TitleRecord>, notes: &str) -> String {
    let boots = record.map(|record| cell(&record.boots, false));
    let runs = record.map(|record| cell(&record.runs, false));
    let matches = record.map(|record| cell(&record.matches, true));
    let optimised = record.map(|record| match record.optimised.verdict {
        Verdict::Yes => "same".to_owned(),
        Verdict::No => "differs".to_owned(),
        Verdict::Unmeasured => "not measured".to_owned(),
    });
    let note = notes_for(record, notes);
    format!(
        "| {} | {} | {} | {} | {} | {} | {} | {} |",
        escape(title),
        escape(dumps),
        escape(bios),
        boots.as_deref().unwrap_or("not measured"),
        runs.as_deref().unwrap_or("not measured"),
        matches.as_deref().unwrap_or("not measured"),
        optimised.as_deref().unwrap_or("not measured"),
        escape(&note),
    )
}

/// A column's cell.
fn cell(outcome: &Outcome, with_evidence: bool) -> String {
    match outcome.verdict {
        Verdict::Yes => {
            if with_evidence && outcome.first_evidence().is_some() {
                "yes (trace)".to_owned()
            } else {
                "yes".to_owned()
            }
        }
        Verdict::No => "no".to_owned(),
        Verdict::Unmeasured => "not measured".to_owned(),
    }
}

/// The notes column: what the catalogue says, then what the measurements say.
fn notes_for(record: Option<&TitleRecord>, notes: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !notes.is_empty() {
        parts.push(notes.to_owned());
    }
    if let Some(record) = record {
        for outcome in [
            &record.boots,
            &record.runs,
            &record.matches,
            &record.optimised,
        ] {
            let reason = outcome.reason.trim();
            if !reason.is_empty() && !parts.iter().any(|part| part == reason) {
                parts.push(short(reason, 90));
            }
        }
    }
    parts.join("; ")
}

/// A run's facts, in one line.
fn run_facts(run: &RunFacts) -> String {
    let mut facts = vec![
        format!("{} frames", run.frames),
        format!("{} instructions", run.instructions),
        format!("{} cycles", run.cycles),
        format!("{} disc bytes", run.disc_bytes),
    ];
    if let Some(digest) = &run.digest {
        facts.push(format!("picture `{digest}`"));
    }
    if let Some(artifact) = &run.artifact {
        facts.push(format!("capture `{artifact}`"));
    }
    if let Some(stop) = &run.stop {
        facts.push(format!("stopped: {stop}"));
    }
    facts.join(", ")
}

/// How two captures differ, in one line.
fn difference_facts(difference: &crate::compare::Difference) -> String {
    use crate::compare::Difference;
    match difference {
        Difference::Identical => "the same picture, pixel for pixel".to_owned(),
        Difference::Pixels { differing, first } => {
            format!(
                "{differing} pixels differ, the first at ({}, {})",
                first.0, first.1
            )
        }
        Difference::Geometry {
            original,
            optimised,
        } => format!(
            "the sizes differ: original {}x{}, optimised {}x{}",
            original.0, original.1, optimised.0, optimised.1
        ),
    }
}

/// A reason, cut to a length a table can carry.
fn short(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

/// Keep a pipe out of a table cell.
fn escape(text: &str) -> String {
    text.replace('|', "\\|")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{Outcome, RunFacts};
    use retro3do_core::profile::Profile;

    fn catalog() -> Catalog {
        Catalog::parse(
            r#"
[[title]]
name = "Doom"
dumps = ["Doom (USA).chd"]
bios = "panafz10.bin"

[[title]]
name = "Gex"
notes = "no dump in the library"
"#,
        )
        .expect("parses")
    }

    fn record() -> TitleRecord {
        TitleRecord {
            title: "Doom".to_owned(),
            slug: "doom".to_owned(),
            dump: "Doom (USA).chd".to_owned(),
            bios: "panafz10.bin".to_owned(),
            boots: Outcome::yes(
                "reached its own start screen",
                vec!["target/doom.ppm".into()],
            ),
            runs: Outcome::yes("animated for 300 frames", vec![]),
            matches: Outcome::unmeasured("no FZ-1 capture exists for this title"),
            optimised: Outcome::yes(
                "the same source picture",
                vec!["crates/trace/doom.trace".into()],
            ),
            original: Some(RunFacts {
                profile: Profile::Original,
                frames: 300,
                instructions: 1234,
                cycles: 5678,
                stop: None,
                digest: Some("a".repeat(64)),
                artifact: Some("target/library/doom/original.ppm".into()),
                disc_bytes: 4096,
                disc_reads: 2,
                drive_commands: vec![0x00],
                last_accesses: Vec::new(),
            }),
            optimised_run: Some(RunFacts {
                profile: Profile::Optimised,
                frames: 300,
                instructions: 1234,
                cycles: 5678,
                stop: None,
                digest: Some("a".repeat(64)),
                artifact: Some("target/library/doom/optimised.ppm".into()),
                disc_bytes: 4096,
                disc_reads: 2,
                drive_commands: vec![0x00],
                last_accesses: Vec::new(),
            }),
            difference: None,
        }
    }

    #[test]
    fn a_measured_title_shows_its_verdicts() {
        //! Authority: SCOPE.md, C7; the project's own table format.
        let table = render(&catalog(), &[record()]);
        let row = table
            .lines()
            .find(|line| line.starts_with("| Doom"))
            .expect("Doom has a row");
        assert!(row.contains("| yes | yes | not measured | same |"), "{row}");
        assert!(row.contains("Doom (USA).chd"), "{row}");
        assert!(row.contains("panafz10.bin"), "{row}");
    }

    #[test]
    fn an_unmeasured_title_says_so_and_never_claims_anything() {
        //! Authority: SCOPE.md, C7; the project's own table format.
        let table = render(&catalog(), &[record()]);
        let row = table
            .lines()
            .find(|line| line.starts_with("| Gex"))
            .expect("Gex has a row");
        assert!(row.contains("not measured"), "{row}");
        assert!(!row.contains("| yes |"), "{row}");
        assert!(!row.contains("| no |"), "{row}");
    }

    #[test]
    fn the_detail_names_the_evidence() {
        //! Authority: SCOPE.md, C7; the project's own table format.
        let table = render(&catalog(), &[record()]);
        assert!(table.contains("#### Doom"), "{table}");
        assert!(table.contains("`target/doom.ppm`"), "{table}");
        assert!(
            table.contains("no FZ-1 capture exists for this title"),
            "{table}"
        );
        assert!(table.contains("300 frames"), "{table}");
    }

    #[test]
    fn a_pipe_in_a_note_cannot_break_the_table() {
        //! Authority: SCOPE.md, C7; the project's own table format.
        let mut record = record();
        record.boots = Outcome::no("drew the wrong | thing", vec![]);
        let table = render(&catalog(), &[record]);
        let row = table
            .lines()
            .find(|line| line.starts_with("| Doom"))
            .expect("Doom has a row");
        assert!(row.contains("wrong \\| thing"), "{row}");
    }
}
