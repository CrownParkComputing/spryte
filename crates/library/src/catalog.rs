// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The acceptance list: which titles the project claims, and which image of
//! each one it holds.
//!
//! Authority: SCOPE.md, C7 ("the table filled for every title in
//! ~/3do-library/games"); docs/compatibility.md, "The library".
//!
//! The corpus is not consulted here: a title is not a hardware fact, it is a
//! shopping list. What the corpus does settle is what happens when the
//! machine runs one, and that is measured elsewhere.

use std::fmt;

/// One title of the acceptance list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Title {
    /// The title's name, as the table shows it.
    pub name: String,
    /// The images this project holds, in disc order. Empty when it holds none.
    pub dumps: Vec<String>,
    /// The BIOS the title is run with, as a file name in the BIOS directory.
    pub bios: String,
    /// Anything about the title the table should carry.
    pub notes: String,
}

impl Title {
    /// A name that is safe to use as a directory or file name.
    pub fn slug(&self) -> String {
        slug(&self.name)
    }
}

/// The acceptance list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    pub titles: Vec<Title>,
}

impl Catalog {
    /// Parse a catalogue from TOML.
    pub fn parse(text: &str) -> Result<Catalog, String> {
        let value: toml::Value =
            toml::from_str(text).map_err(|error| format!("the catalogue is not TOML: {error}"))?;
        let rows = value
            .get("title")
            .and_then(toml::Value::as_array)
            .ok_or("the catalogue has no [[title]] rows")?;
        let mut titles = Vec::new();
        for row in rows {
            let name = row
                .get("name")
                .and_then(toml::Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .ok_or("a [[title]] row has no name")?
                .to_owned();
            let dumps = row
                .get("dumps")
                .and_then(toml::Value::as_array)
                .map(|dumps| {
                    dumps
                        .iter()
                        .filter_map(toml::Value::as_str)
                        .map(str::trim)
                        .filter(|dump| !dump.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let bios = row
                .get("bios")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned();
            let notes = row
                .get("notes")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned();
            titles.push(Title {
                name,
                dumps,
                bios,
                notes,
            });
        }
        Ok(Catalog { titles })
    }

    /// The title with this name, if the list holds one.
    pub fn title(&self, name: &str) -> Option<&Title> {
        self.titles.iter().find(|title| title.name == name)
    }
}

/// A directory-safe name for a title.
pub fn slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}

impl fmt::Display for Catalog {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} titles", self.titles.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[[title]]
name = "Doom"
dumps = ["Doom (USA).chd"]
bios = "panafz10.bin"
notes = ""

[[title]]
name = "Wing Commander III - Heart of the Tiger"
dumps = ["Wing Commander III - Heart of the Tiger (USA, Europe) (Disc 1).chd"]
bios = "panafz10.bin"
notes = "two discs: the second is in a playlist"

[[title]]
name = "Gex"
"#;

    #[test]
    fn reads_the_acceptance_list() {
        //! Authority: SCOPE.md, C7; the project's own catalogue format.
        let catalog = Catalog::parse(SAMPLE).expect("parses");
        assert_eq!(catalog.titles.len(), 3);
        let doom = catalog.title("Doom").expect("Doom is listed");
        assert_eq!(doom.dumps, ["Doom (USA).chd"]);
        assert_eq!(doom.bios, "panafz10.bin");
        assert_eq!(doom.notes, "");
        let gex = catalog.title("Gex").expect("Gex is listed");
        assert!(gex.dumps.is_empty(), "a title with no dump says so");
        assert!(catalog.title("Road Rash").is_none());
    }

    #[test]
    fn a_row_without_a_name_is_refused() {
        //! Authority: SCOPE.md, C7; the project's own catalogue format.
        let error = Catalog::parse("[[title]]\ndumps = [\"a.chd\"]\n").expect_err("refused");
        assert!(error.contains("no name"), "{error}");
    }

    #[test]
    fn slugs_are_directory_safe() {
        //! Authority: the project's own catalogue format.
        assert_eq!(slug("Doom"), "doom");
        assert_eq!(
            slug("Wing Commander III - Heart of the Tiger"),
            "wing-commander-iii-heart-of-the-tiger"
        );
        assert_eq!(slug("Alone in the Dark 2 (USA)"), "alone-in-the-dark-2-usa");
        assert_eq!(slug("  "), "");
    }
}
