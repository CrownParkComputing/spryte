// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! What a measurement says about one title.
//!
//! Authority: SCOPE.md, C7 ("the table filled for every title ... with the
//! Matches column backed by traces rather than opinion"); docs/compatibility.md,
//! "What working means for a title"; CLEAN-ROOM.md, section 6.
//!
//! Every column of the compatibility table is one of these outcomes, and an
//! outcome is one of three verdicts: measured yes, measured no, or not
//! measured. "Not measured" is not a failure and not a pass; it says the
//! project has not looked, and why. A verdict of yes carries the evidence it
//! rests on, because a claim nobody can check is an opinion.

use retro3do_core::profile::Profile;

use crate::compare::Difference;

/// What a column of the table says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Measured, and the answer was yes.
    Yes,
    /// Measured, and the answer was no.
    No,
    /// Not measured. The reason says why.
    Unmeasured,
}

impl Verdict {
    /// The verdict's word, as it appears in a record.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Yes => "yes",
            Verdict::No => "no",
            Verdict::Unmeasured => "unmeasured",
        }
    }

    /// Read a verdict's word.
    pub fn parse(text: &str) -> Option<Verdict> {
        match text.trim() {
            "yes" => Some(Verdict::Yes),
            "no" => Some(Verdict::No),
            "unmeasured" => Some(Verdict::Unmeasured),
            _ => None,
        }
    }
}

/// One column's outcome: the verdict, the reason, and what it rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub verdict: Verdict,
    /// Why the verdict is what it is. Never empty.
    pub reason: String,
    /// The evidence: a trace, a capture, a log. Paths, relative to the root.
    pub evidence: Vec<String>,
}

impl Outcome {
    /// A measured yes.
    pub fn yes(reason: impl Into<String>, evidence: Vec<String>) -> Outcome {
        Outcome {
            verdict: Verdict::Yes,
            reason: reason.into(),
            evidence,
        }
    }

    /// A measured no.
    pub fn no(reason: impl Into<String>, evidence: Vec<String>) -> Outcome {
        Outcome {
            verdict: Verdict::No,
            reason: reason.into(),
            evidence,
        }
    }

    /// Not measured, and why.
    pub fn unmeasured(reason: impl Into<String>) -> Outcome {
        Outcome {
            verdict: Verdict::Unmeasured,
            reason: reason.into(),
            evidence: Vec::new(),
        }
    }

    /// The first piece of evidence, if there is one.
    pub fn first_evidence(&self) -> Option<&str> {
        self.evidence.first().map(String::as_str)
    }
}

/// What one profile's run of a title did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFacts {
    /// The profile the run was made under.
    pub profile: Profile,
    /// Completed frames.
    pub frames: u64,
    /// Instructions the CPU attempted.
    pub instructions: u64,
    /// CPU cycles the run consumed.
    pub cycles: u64,
    /// Why the run ended, if it ended early.
    pub stop: Option<String>,
    /// The SHA-256 of the final picture, if there was one.
    pub digest: Option<String>,
    /// The captured picture, if one was kept.
    pub artifact: Option<String>,
    /// Bytes the program read from the disc.
    pub disc_bytes: u64,
    /// How many times the program asked the disc for something.
    pub disc_reads: u64,
    /// The command bytes the machine wrote to the drive's command register.
    pub drive_commands: Vec<u8>,
    /// The last bus accesses the machine made, as it saw them.
    pub last_accesses: Vec<String>,
}

impl RunFacts {
    /// A run that never happened.
    pub fn none(profile: Profile) -> RunFacts {
        RunFacts {
            profile,
            frames: 0,
            instructions: 0,
            cycles: 0,
            stop: None,
            digest: None,
            artifact: None,
            disc_bytes: 0,
            disc_reads: 0,
            drive_commands: Vec::new(),
            last_accesses: Vec::new(),
        }
    }
}

/// Everything measured about one title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleRecord {
    /// The title's name, as the catalogue has it.
    pub title: String,
    /// A short name for the title: the file names its artefacts carry.
    pub slug: String,
    /// The image the title was measured on.
    pub dump: String,
    /// The BIOS the title was measured with.
    pub bios: String,
    /// Did the title's own boot code reach its own start screen?
    pub boots: Outcome,
    /// Does it play?
    pub runs: Outcome,
    /// Does it do what the FZ-1 does?
    pub matches: Outcome,
    /// Is the optimised profile indistinguishable from the original one?
    pub optimised: Outcome,
    /// The original profile's run.
    pub original: Option<RunFacts>,
    /// The optimised profile's run.
    pub optimised_run: Option<RunFacts>,
    /// How the two runs' pictures differ.
    pub difference: Option<Difference>,
}

impl TitleRecord {
    /// A record for a title that has not been measured.
    pub fn unmeasured(title: &str, reason: &str) -> TitleRecord {
        TitleRecord {
            title: title.to_owned(),
            slug: String::new(),
            dump: String::new(),
            bios: String::new(),
            boots: Outcome::unmeasured(reason),
            runs: Outcome::unmeasured(reason),
            matches: Outcome::unmeasured(reason),
            optimised: Outcome::unmeasured(reason),
            original: None,
            optimised_run: None,
            difference: None,
        }
    }

    /// Parse every record in a TOML document.
    pub fn parse_all(text: &str) -> Result<Vec<TitleRecord>, String> {
        let value: toml::Value = toml::from_str(text)
            .map_err(|error| format!("the measurements are not TOML: {error}"))?;
        let rows = value
            .get("record")
            .and_then(toml::Value::as_array)
            .ok_or("the measurements have no [[record]] rows")?;
        let mut records = Vec::new();
        for row in rows {
            records.push(parse_record(row)?);
        }
        Ok(records)
    }

    /// The record as TOML.
    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        out.push_str("[[record]]\n");
        out.push_str(&format!("title = {}\n", quote(&self.title)));
        out.push_str(&format!("slug = {}\n", quote(&self.slug)));
        out.push_str(&format!("dump = {}\n", quote(&self.dump)));
        out.push_str(&format!("bios = {}\n", quote(&self.bios)));
        for (name, outcome) in [
            ("boots", &self.boots),
            ("runs", &self.runs),
            ("matches", &self.matches),
            ("optimised", &self.optimised),
        ] {
            out.push_str(&format!("\n[record.{name}]\n"));
            out.push_str(&format!("verdict = {}\n", quote(outcome.verdict.as_str())));
            out.push_str(&format!("reason = {}\n", quote(&outcome.reason)));
            if !outcome.evidence.is_empty() {
                let items: Vec<String> = outcome.evidence.iter().map(|e| quote(e)).collect();
                out.push_str(&format!("evidence = [{}]\n", items.join(", ")));
            }
        }
        if let Some(run) = &self.original {
            out.push_str(&run.to_toml("original"));
        }
        if let Some(run) = &self.optimised_run {
            out.push_str(&run.to_toml("optimised_run"));
        }
        if let Some(difference) = &self.difference {
            out.push_str(&difference_to_toml(difference));
        }
        out
    }
}

impl RunFacts {
    fn to_toml(&self, name: &str) -> String {
        let mut out = format!("\n[record.{name}]\n");
        out.push_str(&format!("profile = {}\n", quote(&self.profile.to_string())));
        out.push_str(&format!("frames = {}\n", self.frames));
        out.push_str(&format!("instructions = {}\n", self.instructions));
        out.push_str(&format!("cycles = {}\n", self.cycles));
        out.push_str(&format!("disc_reads = {}\n", self.disc_reads));
        out.push_str(&format!("disc_bytes = {}\n", self.disc_bytes));
        if let Some(stop) = &self.stop {
            out.push_str(&format!("stop = {}\n", quote(stop)));
        }
        if let Some(digest) = &self.digest {
            out.push_str(&format!("digest = {}\n", quote(digest)));
        }
        if let Some(artifact) = &self.artifact {
            out.push_str(&format!("artifact = {}\n", quote(artifact)));
        }
        if !self.drive_commands.is_empty() {
            let bytes: String = self
                .drive_commands
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<Vec<_>>()
                .join("");
            out.push_str(&format!("drive_commands = {}\n", quote(&bytes)));
        }
        if !self.last_accesses.is_empty() {
            let items: Vec<String> = self
                .last_accesses
                .iter()
                .map(|entry| quote(entry))
                .collect();
            out.push_str(&format!("last_accesses = [{}]\n", items.join(", ")));
        }
        out
    }
}

/// A TOML basic string.
fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn text(row: &toml::Value, key: &str) -> String {
    row.get(key)
        .and_then(toml::Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn number(row: &toml::Value, key: &str) -> u64 {
    row.get(key)
        .and_then(toml::Value::as_integer)
        .and_then(|value| u64::try_from(value).ok())
        .unwrap_or_default()
}

fn outcome(row: &toml::Value, key: &str) -> Result<Outcome, String> {
    let section = row
        .get(key)
        .ok_or_else(|| format!("a record has no [{key}] section"))?;
    let verdict =
        Verdict::parse(&text(section, "verdict")).ok_or_else(|| format!("{key} has no verdict"))?;
    let evidence = section
        .get("evidence")
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(Outcome {
        verdict,
        reason: text(section, "reason"),
        evidence,
    })
}

fn run(row: &toml::Value, key: &str) -> Option<RunFacts> {
    let section = row.get(key)?;
    let profile = match text(section, "profile").as_str() {
        "original" => Profile::Original,
        _ => Profile::Optimised,
    };
    let drive_commands = match section.get("drive_commands").and_then(toml::Value::as_str) {
        Some(text) if !text.is_empty() => text
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| {
                std::str::from_utf8(pair)
                    .ok()
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            })
            .collect(),
        _ => Vec::new(),
    };
    let last_accesses = section
        .get("last_accesses")
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some(RunFacts {
        profile,
        frames: number(section, "frames"),
        instructions: number(section, "instructions"),
        cycles: number(section, "cycles"),
        stop: section
            .get("stop")
            .and_then(toml::Value::as_str)
            .map(str::to_owned),
        digest: section
            .get("digest")
            .and_then(toml::Value::as_str)
            .map(str::to_owned),
        artifact: section
            .get("artifact")
            .and_then(toml::Value::as_str)
            .map(str::to_owned),
        disc_bytes: number(section, "disc_bytes"),
        disc_reads: number(section, "disc_reads"),
        drive_commands,
        last_accesses,
    })
}

fn difference_to_toml(difference: &Difference) -> String {
    let mut out = String::from("\n[record.difference]\n");
    match difference {
        Difference::Identical => out.push_str("kind = \"identical\"\n"),
        Difference::Pixels { differing, first } => {
            out.push_str("kind = \"pixels\"\n");
            out.push_str(&format!("differing = {differing}\n"));
            out.push_str(&format!("first_x = {}\n", first.0));
            out.push_str(&format!("first_y = {}\n", first.1));
        }
        Difference::Geometry {
            original,
            optimised,
        } => {
            out.push_str("kind = \"geometry\"\n");
            out.push_str(&format!("original = \"{}x{}\"\n", original.0, original.1));
            out.push_str(&format!(
                "optimised = \"{}x{}\"\n",
                optimised.0, optimised.1
            ));
        }
    }
    out
}

fn parse_difference(row: &toml::Value) -> Option<Difference> {
    let section = row.get("difference")?;
    match text(section, "kind").as_str() {
        "identical" => Some(Difference::Identical),
        "pixels" => Some(Difference::Pixels {
            differing: number(section, "differing") as usize,
            first: (
                number(section, "first_x") as usize,
                number(section, "first_y") as usize,
            ),
        }),
        "geometry" => {
            let size = |key: &str| {
                let value = text(section, key);
                let mut parts = value.split('x');
                let width = parts.next().unwrap_or("0").parse().unwrap_or(0);
                let height = parts.next().unwrap_or("0").parse().unwrap_or(0);
                (width, height)
            };
            Some(Difference::Geometry {
                original: size("original"),
                optimised: size("optimised"),
            })
        }
        _ => None,
    }
}

fn parse_record(row: &toml::Value) -> Result<TitleRecord, String> {
    let title = text(row, "title");
    if title.is_empty() {
        return Err("a record has no title".into());
    }
    Ok(TitleRecord {
        title,
        slug: text(row, "slug"),
        dump: text(row, "dump"),
        bios: text(row, "bios"),
        boots: outcome(row, "boots")?,
        runs: outcome(row, "runs")?,
        matches: outcome(row, "matches")?,
        optimised: outcome(row, "optimised")?,
        original: run(row, "original"),
        optimised_run: run(row, "optimised_run"),
        difference: parse_difference(row),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured() -> TitleRecord {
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
            matches: Outcome::no(
                "diverged from the capture",
                vec!["crates/trace/doom.trace".into()],
            ),
            optimised: Outcome::yes("the same source picture", vec![]),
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
                drive_commands: vec![0x00, 0x01],
                last_accesses: vec!["r 0x03400540 clio 544".to_owned()],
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
                drive_commands: vec![0x00, 0x01],
                last_accesses: vec!["r 0x03400540 clio 544".to_owned()],
            }),
            difference: Some(Difference::Identical),
        }
    }

    #[test]
    fn a_record_round_trips_through_toml() {
        //! Authority: SCOPE.md, C7; the project's own measurement format.
        let record = measured();
        let text = record.to_toml();
        let parsed = TitleRecord::parse_all(&text).expect("parses");
        assert_eq!(parsed, vec![record.clone()]);
    }

    #[test]
    fn an_unmeasured_record_round_trips_too() {
        //! Authority: SCOPE.md, C7; the project's own measurement format.
        let record = TitleRecord::unmeasured("Gex", "no dump in the library");
        let parsed = TitleRecord::parse_all(&record.to_toml()).expect("parses");
        assert_eq!(parsed, vec![record]);
    }

    #[test]
    fn a_difference_round_trips_through_toml() {
        //! Authority: SCOPE.md, C7; the project's own measurement format.
        for difference in [
            Difference::Identical,
            Difference::Pixels {
                differing: 12,
                first: (3, 4),
            },
            Difference::Geometry {
                original: (320, 240),
                optimised: (640, 480),
            },
        ] {
            let mut record = measured();
            record.difference = Some(difference.clone());
            let parsed = TitleRecord::parse_all(&record.to_toml()).expect("parses");
            assert_eq!(parsed[0].difference, Some(difference));
        }
    }

    #[test]
    fn a_record_without_a_verdict_is_refused() {
        //! Authority: SCOPE.md, C7; the project's own measurement format.
        let text = "[[record]]\ntitle = \"Doom\"\n[record.boots]\nverdict = \"perhaps\"\n";
        let error = TitleRecord::parse_all(text).expect_err("refused");
        assert!(error.contains("verdict"), "{error}");
    }

    #[test]
    fn verdicts_have_one_spelling() {
        //! Authority: SCOPE.md, C7; the project's own measurement format.
        for verdict in [Verdict::Yes, Verdict::No, Verdict::Unmeasured] {
            assert_eq!(Verdict::parse(verdict.as_str()), Some(verdict));
        }
        assert_eq!(Verdict::parse("maybe"), None);
    }
}
