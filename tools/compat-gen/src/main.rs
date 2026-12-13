// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// The compatibility table's tool.
//
//   compat-gen               render the table section into the document
//   compat-gen --check       prove the table's claims against the tree
//   compat-gen --check --images
//                            also hash every image in the library and compare
//                            it with the digest the catalogue records
//
// The table itself is rendered by retro3do-library::table::render, from the
// catalogue and the measurement records. This tool writes that rendering and
// checks it, so the two cannot drift apart.
//
// Authority: SCOPE.md, milestone C7; docs/compatibility.md. Host policy, not
// a hardware claim.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use compat_gen::{
    check, load_catalogue, load_records, render, update, CATALOGUE, DOCUMENT, RECORDS_DIR,
};

const USAGE: &str =
    "Usage: compat-gen [--check] [--images] [--catalogue PATH] [--document PATH] [--records DIR]

  (no arguments)  render the table section into the document
  --check         prove the table's claims against the tree; change nothing
  --images        with --check, hash every image in the library and compare
  --catalogue     the catalogue to read (default: $SPRYTE_CORE_DIR/spec/compatibility.toml,
                  SPRYTE_CORE_DIR defaulting to ../spryte-core)
  --document      the document to render or check (default: $SPRYTE_CORE_DIR/docs/compatibility.md)
  --records       the measurement records (default: assets/compat/records)";

struct Arguments {
    check: bool,
    images: bool,
    catalogue: String,
    document: String,
    records: String,
}

fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Arguments, String> {
    let mut check = false;
    let mut images = false;
    // The catalogue and the document live in the spryte-core repository
    // (spec/ and docs/); the records and their frames live here.
    let core = std::env::var("SPRYTE_CORE_DIR").unwrap_or_else(|_| "../spryte-core".to_string());
    let mut catalogue = format!("{core}/{CATALOGUE}");
    let mut document = format!("{core}/{DOCUMENT}");
    let mut records = RECORDS_DIR.to_string();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--check" => check = true,
            "--images" => images = true,
            "--help" => return Err(USAGE.to_string()),
            "--catalogue" => {
                catalogue = arguments
                    .next()
                    .ok_or_else(|| "--catalogue needs a path".to_string())?;
            }
            "--document" => {
                document = arguments
                    .next()
                    .ok_or_else(|| "--document needs a path".to_string())?;
            }
            "--records" => {
                records = arguments
                    .next()
                    .ok_or_else(|| "--records needs a directory".to_string())?;
            }
            other => return Err(format!("unknown option {other:?}\n{USAGE}")),
        }
    }
    Ok(Arguments {
        check,
        images,
        catalogue,
        document,
        records,
    })
}

fn main() -> ExitCode {
    let arguments = match parse(std::env::args().skip(1)) {
        Ok(arguments) => arguments,
        Err(message) => {
            eprintln!("compat-gen: {message}");
            return ExitCode::FAILURE;
        }
    };
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("compat-gen: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: &Arguments) -> Result<(), String> {
    let catalogue = load_catalogue(&arguments.catalogue)?;
    let records = load_records(&arguments.records)?;
    let document = fs::read_to_string(&arguments.document)
        .map_err(|error| format!("{}: {error}", arguments.document))?;

    if arguments.check {
        let problems = check(&catalogue, &records, &document, arguments.images);
        if problems.is_empty() {
            println!(
                "compat-gen: {} titles, {} records, the table's claims check out against the tree",
                catalogue.catalog.titles.len(),
                records.len()
            );
            return Ok(());
        }
        for problem in &problems {
            println!("compat-gen: {problem}");
        }
        return Err(format!("{} problems", problems.len()));
    }

    let block = render(&catalogue, &records);
    let updated = update(&document, &block);
    if updated == document {
        println!("compat-gen: the table is already current");
        return Ok(());
    }
    if let Some(parent) = Path::new(&arguments.document).parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    fs::write(&arguments.document, &updated)
        .map_err(|error| format!("{}: {error}", arguments.document))?;
    println!(
        "compat-gen: rendered {} titles and {} records into {}",
        catalogue.catalog.titles.len(),
        records.len(),
        arguments.document
    );
    Ok(())
}
