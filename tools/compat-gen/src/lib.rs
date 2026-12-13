// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// The compatibility table's gate.
//
//   compat-gen            render the table section into docs/compatibility.md
//   compat-gen --check    prove the table's claims against the tree
//   compat-gen --check --images
//                          also hash every image in the library and compare
//                          it with the digest the catalogue records
//
// The table is rendered by retro3do-library::table::render, from the catalogue
// in spec/compatibility.toml and the measurement records under
// assets/compat/records. This tool writes that rendering and checks it, so
// the writer and the gate cannot drift apart: both call the same renderer.
//
// The check is the point. A compatibility table filled from expectation is a
// list of opinions, and an opinion is not evidence that a machine behaves
// like the hardware. So a claim has rules:
//
//   yes    it was measured, and the measurement is in this repository: the
//          evidence exists, it is committed, and it is of the right kind —
//          a golden trace under crates/trace for Matches, a captured frame
//          under assets for Boots.
//   no     it was measured, and it did not work; the reason says where it
//          stopped.
//   not measured
//          nobody has looked yet, and the reason says why.
//
// A Matches claim without a golden trace is rejected. That is milestone C7
// of SCOPE.md stated as a check rather than as an intention.
//
// Authority: SCOPE.md, milestone C7; docs/compatibility.md, the table and the
// meaning of each column. Host policy, not a hardware claim: nothing here
// describes what the 3DO does, only what this repository is allowed to assert.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use retro3do_library::catalog::Catalog;
use retro3do_library::record::{TitleRecord, Verdict};
use toml::Value;

pub const CATALOGUE: &str = "spec/compatibility.toml";
pub const DOCUMENT: &str = "docs/compatibility.md";
pub const RECORDS_DIR: &str = "assets/compat/records";
pub const TRACE_DIR: &str = "crates/trace";
pub const ASSETS_DIR: &str = "assets";
pub const BLOCK_START: &str = "<!-- compat-gen:table:start -->";
pub const BLOCK_END: &str = "<!-- compat-gen:table:end -->";

/// The columns of the table, in the order it shows them.
pub const COLUMNS: [&str; 4] = ["boots", "runs", "matches", "optimised"];

/// One title of the library, as the catalogue records it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Listing {
    /// The title's name, as the table shows it.
    pub name: String,
    /// Who made it, as the public listing gives it.
    pub developer: String,
    /// Who published it.
    pub publisher: String,
    /// Its first release date.
    pub released: String,
    /// The regions it was released in.
    pub regions: Vec<String>,
    /// Where the row came from: `listing` or `project`.
    pub source: String,
    /// The images this project holds for it.
    pub dumps: Vec<String>,
}

/// The catalogue, and the parts of it this tool reads and the library's
/// parser does not.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Catalogue {
    /// The titles, as the library's parser reads them.
    pub catalog: Catalog,
    /// The listing's facts about every title.
    pub titles: Vec<Listing>,
    /// The digest of each image each title names, by title and file name.
    pub digests: BTreeMap<String, BTreeMap<String, String>>,
    /// The directory the project's images live in. Outside the repository.
    pub games: PathBuf,
    /// The directory the BIOS images live in. Outside the repository.
    pub bios: PathBuf,
}

/// A problem the gate found.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Problem {
    pub where_: String,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.where_, self.message)
    }
}

/// Expand a leading `~/` against the user's home directory.
pub fn expand_home(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(path)
}

/// Read the catalogue.
pub fn load_catalogue(path: &str) -> Result<Catalogue, String> {
    let raw = fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let catalog = Catalog::parse(&raw)?;
    let parsed: Value = toml::from_str(&raw).map_err(|error| format!("{path}: {error}"))?;
    let library = parsed
        .get("library")
        .ok_or_else(|| format!("{path}: no [library] table"))?;
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };

    let mut digests = BTreeMap::new();
    let mut titles = Vec::new();
    for row in parsed
        .get("title")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let name = text(row, "name");
        let mut images = BTreeMap::new();
        if let Some(table) = row.get("sha256").and_then(Value::as_table) {
            for (image, digest) in table {
                if let Some(digest) = digest.as_str() {
                    images.insert(image.clone(), digest.trim().to_string());
                }
            }
        }
        if !images.is_empty() {
            digests.insert(name.clone(), images);
        }
        titles.push(Listing {
            name,
            developer: text(row, "developer"),
            publisher: text(row, "publisher"),
            released: text(row, "released"),
            regions: row
                .get("regions")
                .and_then(Value::as_array)
                .map(|regions| {
                    regions
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|region| !region.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            source: text(row, "source"),
            dumps: row
                .get("dumps")
                .and_then(Value::as_array)
                .map(|dumps| {
                    dumps
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|dump| !dump.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        });
    }

    Ok(Catalogue {
        catalog,
        titles,
        digests,
        games: expand_home(&text(library, "games")),
        bios: expand_home(&text(library, "bios")),
    })
}

/// Read every measurement record in a directory.
pub fn load_records(directory: &str) -> Result<Vec<TitleRecord>, String> {
    let mut records = Vec::new();
    let path = Path::new(directory);
    if !path.is_dir() {
        // No measurement has been made yet. That is a state, not an error.
        return Ok(records);
    }
    let mut files: Vec<PathBuf> = fs::read_dir(path)
        .map_err(|error| format!("{directory}: {error}"))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|entry| {
            entry
                .extension()
                .is_some_and(|extension| extension == "toml")
        })
        .collect();
    files.sort();
    for file in files {
        let text =
            fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        let mut parsed = TitleRecord::parse_all(&text)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        records.append(&mut parsed);
    }
    Ok(records)
}

/// The table, as it is written into the document.
///
/// The titles this project holds an image of are rendered by the library's
/// own renderer, from the catalogue and the measurement records; the rest of
/// the library is rendered here, from the listing's facts.
pub fn render(catalogue: &Catalogue, records: &[TitleRecord]) -> String {
    let held: Vec<retro3do_library::catalog::Title> = catalogue
        .catalog
        .titles
        .iter()
        .filter(|title| !title.dumps.is_empty())
        .cloned()
        .collect();
    let mut out = String::new();
    out.push_str("\n### The titles this project holds\n\n");
    out.push_str(&retro3do_library::table::render(
        &Catalog { titles: held },
        records,
    ));
    out.push_str("\n### The rest of the library\n\n");
    out.push_str(&library_table(catalogue));
    out
}

/// The library's other titles, with the facts the public listing gives.
fn library_table(catalogue: &Catalogue) -> String {
    let mut out = String::new();
    out.push_str("| Title | Developer | Publisher | Released | Regions | Provenance |\n");
    out.push_str("|---|---|---|---|---|---|\n");
    let mut titles: Vec<&Listing> = catalogue
        .titles
        .iter()
        .filter(|title| title.dumps.is_empty())
        .collect();
    titles.sort_by(|left, right| left.name.cmp(&right.name));
    for title in titles {
        let provenance = match title.source.as_str() {
            "listing" => "public listing",
            _ => "the project's earlier list; the public listing does not carry it",
        };
        let cells = [
            cell(&title.name),
            cell(&title.developer),
            cell(&title.publisher),
            cell(&title.released),
            cell(&title.regions.join(", ")),
            cell(provenance),
        ];
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
    }
    out
}

/// Keep a pipe out of a table cell.
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

/// The generated section of the document, if it has one.
pub fn generated_block(document: &str) -> Option<&str> {
    let start = document.find(BLOCK_START)? + BLOCK_START.len();
    let end = document.find(BLOCK_END)?;
    if end < start {
        return None;
    }
    Some(&document[start..end])
}

/// Replace the generated section with a new one.
pub fn update(document: &str, block: &str) -> String {
    let start = document.find(BLOCK_START).unwrap_or(0) + BLOCK_START.len();
    let end = document.find(BLOCK_END).unwrap_or(document.len());
    let mut out = String::with_capacity(document.len() + block.len());
    out.push_str(&document[..start]);
    out.push_str(block);
    out.push_str(&document[end..]);
    out
}

/// The gate. Returns every problem it finds.
pub fn check(
    catalogue: &Catalogue,
    records: &[TitleRecord],
    document: &str,
    verify_images: bool,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    problems.extend(check_records(records));
    problems.extend(check_images(catalogue, verify_images));
    problems.extend(check_document(catalogue, records, document));
    problems
}

/// Every claim has to be backed by what it says it is backed by.
fn check_records(records: &[TitleRecord]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for record in records {
        for column in COLUMNS {
            let outcome = match column {
                "boots" => &record.boots,
                "runs" => &record.runs,
                "matches" => &record.matches,
                _ => &record.optimised,
            };
            let where_ = format!("{} ({column})", record.title);
            match outcome.verdict {
                Verdict::Yes => {
                    if outcome.evidence.is_empty() {
                        problems.push(Problem {
                            where_: where_.clone(),
                            message: "yes without evidence".to_string(),
                        });
                    }
                    if column == "matches"
                        && !outcome
                            .evidence
                            .iter()
                            .any(|path| path.starts_with(TRACE_DIR))
                    {
                        problems.push(Problem {
                            where_: where_.clone(),
                            message: format!(
                                "yes without a golden trace under {TRACE_DIR}; a match is a trace, not an opinion"
                            ),
                        });
                    }
                    if column == "boots"
                        && !outcome
                            .evidence
                            .iter()
                            .any(|path| path.starts_with(ASSETS_DIR))
                    {
                        problems.push(Problem {
                            where_: where_.clone(),
                            message: format!("yes without a captured frame under {ASSETS_DIR}"),
                        });
                    }
                }
                Verdict::No | Verdict::Unmeasured => {
                    if outcome.reason.trim().is_empty() {
                        problems.push(Problem {
                            where_: where_.clone(),
                            message: format!(
                                "{} without a reason saying where it stopped, or why it was not measured",
                                outcome.verdict.as_str()
                            ),
                        });
                    }
                }
            }
            for path in &outcome.evidence {
                problems.extend(check_evidence(&where_, path));
            }
        }
    }
    problems
}

/// An evidence path has to exist, and to be a file this repository keeps.
fn check_evidence(where_: &str, path: &str) -> Vec<Problem> {
    let mut problems = Vec::new();
    let local = Path::new(path);
    if !local.exists() {
        problems.push(Problem {
            where_: where_.to_string(),
            message: format!("the evidence {path} is not in the tree"),
        });
        return problems;
    }
    if path.starts_with("target/") {
        problems.push(Problem {
            where_: where_.to_string(),
            message: format!("the evidence {path} is build output; evidence has to be committed"),
        });
        return problems;
    }
    if !tracked(path) {
        problems.push(Problem {
            where_: where_.to_string(),
            message: format!("the evidence {path} is not committed to this repository"),
        });
    }
    problems
}

/// Is this path a file git keeps?
fn tracked(path: &str) -> bool {
    let output = Command::new("git")
        .args(["ls-files", "--error-unmatch", "--", path])
        .output();
    match output {
        Ok(result) => result.status.success(),
        // Without git there is nothing to check against; the file existing is
        // then all the gate can say.
        Err(_) => true,
    }
}

/// The images the catalogue names have to be the images the library holds.
fn check_images(catalogue: &Catalogue, verify_images: bool) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut named: BTreeMap<&str, ()> = BTreeMap::new();
    for title in &catalogue.catalog.titles {
        for dump in &title.dumps {
            named.insert(dump.as_str(), ());
            if !catalogue.games.is_dir() {
                continue;
            }
            let path = catalogue.games.join(dump);
            if !path.is_file() {
                problems.push(Problem {
                    where_: title.name.clone(),
                    message: format!("the dump {dump} is not in the library"),
                });
                continue;
            }
            let digest = catalogue
                .digests
                .get(&title.name)
                .and_then(|images| images.get(dump))
                .cloned();
            match digest {
                None => problems.push(Problem {
                    where_: title.name.clone(),
                    message: format!("the dump {dump} has no recorded SHA-256"),
                }),
                Some(recorded) if verify_images => match sha256(&path) {
                    Ok(actual) if actual.eq_ignore_ascii_case(&recorded) => {}
                    Ok(actual) => problems.push(Problem {
                        where_: title.name.clone(),
                        message: format!(
                            "the dump {dump} has the SHA-256 {actual}, not the recorded {recorded}"
                        ),
                    }),
                    Err(error) => problems.push(Problem {
                        where_: title.name.clone(),
                        message: format!("the dump {dump} could not be read: {error}"),
                    }),
                },
                Some(_) => {}
            }
        }
    }
    if !catalogue.games.is_dir() {
        return problems;
    }
    let entries = match fs::read_dir(&catalogue.games) {
        Ok(entries) => entries,
        Err(error) => {
            problems.push(Problem {
                where_: catalogue.games.display().to_string(),
                message: format!("the library directory could not be read: {error}"),
            });
            return problems;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !named.contains_key(name.as_str()) {
            problems.push(Problem {
                where_: name,
                message: "an image in the library has no row in the table".to_string(),
            });
        }
    }
    problems
}

/// The SHA-256 of a file, read through the host's own digest.
fn sha256(path: &Path) -> Result<String, String> {
    let output = Command::new("sha256sum")
        .arg(path)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err("sha256sum failed".to_string());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string())
}

/// The document has to show what the catalogue and the records say.
fn check_document(catalogue: &Catalogue, records: &[TitleRecord], document: &str) -> Vec<Problem> {
    let mut problems = Vec::new();
    let Some(block) = generated_block(document) else {
        problems.push(Problem {
            where_: DOCUMENT.to_string(),
            message: format!("the table markers {BLOCK_START} and {BLOCK_END} are missing"),
        });
        return problems;
    };
    let expected = render(catalogue, records);
    if block.trim() != expected.trim() {
        problems.push(Problem {
            where_: DOCUMENT.to_string(),
            message: "the table is not what the catalogue and the records render; \
                      run compat-gen to bring it up to date"
                .to_string(),
        });
    }
    for title in &catalogue.catalog.titles {
        if !block.contains(&title.name) {
            problems.push(Problem {
                where_: title.name.clone(),
                message: "the title has no row in the table".to_string(),
            });
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOGUE: &str = r#"
[library]
games = "~/3do-library/games"
bios = "~/3do-library/bios"

[[title]]
name = "Road Rash"
dumps = ["Road Rash (USA).chd"]
bios = "panafz1.bin"
notes = "not measured yet"
sha256 = { "Road Rash (USA).chd" = "732b88ee" }
"#;

    const RECORDS: &str = r#"
[[record]]
title = "Road Rash"

[record.boots]
verdict = "yes"
reason = "reached its own start screen"
evidence = ["assets/compat/frames/road-rash.png"]

[record.runs]
verdict = "unmeasured"
reason = "nobody has looked yet"

[record.matches]
verdict = "unmeasured"
reason = "nobody has looked yet"

[record.optimised]
verdict = "unmeasured"
reason = "nobody has looked yet"
"#;

    #[test]
    fn reads_the_catalogue_and_its_digests() {
        //! Authority: SCOPE.md, C7; the project's own catalogue format.
        let catalogue = load_catalogue_at(CATALOGUE).expect("the catalogue parses");
        assert_eq!(catalogue.catalog.titles.len(), 1);
        let title = &catalogue.catalog.titles[0];
        assert_eq!(title.name, "Road Rash");
        assert_eq!(title.dumps, ["Road Rash (USA).chd"]);
        assert_eq!(
            catalogue
                .digests
                .get("Road Rash")
                .map(|images| images.len()),
            Some(1)
        );
    }

    #[test]
    fn a_match_without_a_trace_is_refused() {
        //! Authority: SCOPE.md, C7 ("Matches backed by traces rather than opinion").
        let mut records = TitleRecord::parse_all(RECORDS).expect("the record parses");
        records[0].matches.verdict = Verdict::Yes;
        records[0].matches.evidence = vec!["assets/compat/frames/road-rash.png".into()];
        let problems = check_records(&records);
        assert!(
            problems
                .iter()
                .any(|problem| problem.message.contains("golden trace")),
            "{problems:?}"
        );
    }

    #[test]
    fn a_yes_without_evidence_is_refused() {
        //! Authority: SCOPE.md, C7.
        let mut records = TitleRecord::parse_all(RECORDS).expect("the record parses");
        records[0].boots.evidence.clear();
        let problems = check_records(&records);
        assert!(
            problems
                .iter()
                .any(|problem| problem.message.contains("without evidence")),
            "{problems:?}"
        );
    }

    #[test]
    fn a_no_without_a_reason_is_refused() {
        //! Authority: SCOPE.md, C7; docs/compatibility.md, "What working means".
        let mut records = TitleRecord::parse_all(RECORDS).expect("the record parses");
        records[0].runs.verdict = Verdict::No;
        records[0].runs.reason = String::new();
        let problems = check_records(&records);
        assert!(
            problems
                .iter()
                .any(|problem| problem.message.contains("without a reason")),
            "{problems:?}"
        );
    }

    #[test]
    fn the_section_is_replaced_between_its_markers() {
        //! Authority: the project's own document format.
        let document = format!("before\n{BLOCK_START}\nold\n{BLOCK_END}\nafter\n");
        let updated = update(&document, "\nnew\n");
        assert!(updated.contains("before"));
        assert!(updated.contains("new"));
        assert!(!updated.contains("old"));
        assert!(updated.contains("after"));
        assert_eq!(generated_block(&updated), Some("\nnew\n"));
    }

    /// The catalogue as it would be read from a file.
    fn load_catalogue_at(text: &str) -> Result<Catalogue, String> {
        let directory = std::env::temp_dir().join("compat-gen-catalogue-test");
        fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let path = directory.join("compatibility.toml");
        fs::write(&path, text).map_err(|error| error.to_string())?;
        load_catalogue(path.to_str().ok_or("no path")?)
    }
}
