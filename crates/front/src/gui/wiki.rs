// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The Wiki section of the settings page: how this machine was written.
//!
//! The text is the repository's own clean-room documentation, bundled at build
//! time with `include_str!`, so what the app says and what `docs/` says cannot
//! drift apart: the build fails if the file moves, and the app ships the same
//! words.

/// The player-facing introduction and clean-room overview.
pub const KNOWLEDGE_MD: &str = include_str!("../../../../docs/introduction.md");

/// The clean-room policy, in full, as `CLEAN-ROOM.md` states it.
pub const CLEANROOM_MD: &str = include_str!("../../../../CLEAN-ROOM.md");

/// The clean-room wiki: how this core was written and where it stands.
pub const CLEANROOM_PAGES: &[(&str, &str)] = &[
    (
        "Introduction",
        include_str!("../../../../docs/introduction.md"),
    ),
    (
        "Clean-room policy",
        include_str!("../../../../CLEAN-ROOM.md"),
    ),
    ("Clean room", include_str!("../../../../docs/clean-room.md")),
    (
        "How this core was built",
        include_str!("../../../../docs/journey.md"),
    ),
    (
        "How a routine is derived",
        include_str!("../../../../docs/derivation.md"),
    ),
    ("The ledger", include_str!("../../../../docs/ledger.md")),
    (
        "Where the machine stands",
        include_str!("../../../../docs/state-of-the-machine.md"),
    ),
    (
        "Two faults, traced",
        include_str!("../../../../docs/investigations.md"),
    ),
    (
        "The two machines",
        include_str!("../../../../docs/two-products.md"),
    ),
    (
        "Compatibility",
        include_str!("../../../../docs/compatibility.md"),
    ),
    (
        "The library, measured",
        include_str!("../../../../docs/compatibility-measurements.md"),
    ),
    ("Roadmap", include_str!("../../../../docs/roadmap.md")),
    (
        "Third-party material",
        include_str!("../../../../docs/third-party.md"),
    ),
];

/// The 3DO wiki: the machine itself, chip by chip, as the corpus describes it.
pub const THREEDO_PAGES: &[(&str, &str)] = &[
    (
        "How close to a real 3DO",
        include_str!("../../../../docs/timing.md"),
    ),
    ("Modules", include_str!("../../../../docs/modules.md")),
    (
        "The machine",
        include_str!("../../../../docs/modules/machine.md"),
    ),
    ("ARM60", include_str!("../../../../docs/modules/arm60.md")),
    ("MADAM", include_str!("../../../../docs/modules/madam.md")),
    ("CLIO", include_str!("../../../../docs/modules/clio.md")),
    ("DSPP", include_str!("../../../../docs/modules/dsp.md")),
    ("Audio", include_str!("../../../../docs/modules/audio.md")),
    ("VDLP", include_str!("../../../../docs/modules/vdlp.md")),
    (
        "Memory map and bus",
        include_str!("../../../../docs/modules/memory.md"),
    ),
    ("OMA", include_str!("../../../../docs/modules/oma.md")),
    ("SPORT", include_str!("../../../../docs/modules/sport.md")),
    (
        "SlowBus and NVRAM",
        include_str!("../../../../docs/modules/slowbus.md"),
    ),
    (
        "Protection",
        include_str!("../../../../docs/modules/mmu.md"),
    ),
    ("XBUS", include_str!("../../../../docs/modules/xbus.md")),
    ("PBUS", include_str!("../../../../docs/modules/pbus.md")),
    (
        "Disc contents",
        include_str!("../../../../docs/modules/disc.md"),
    ),
    (
        "CD-ROM drive",
        include_str!("../../../../docs/modules/drive.md"),
    ),
    (
        "Launching a disc",
        include_str!("../../../../docs/modules/launch.md"),
    ),
    ("Hardware", include_str!("../../../../docs/hardware.md")),
    (
        "Golden traces",
        include_str!("../../../../docs/hardware/traces.md"),
    ),
    (
        "Capturing a trace",
        include_str!("../../../../docs/hardware/capture.md"),
    ),
    ("Reference", include_str!("../../../../docs/reference.md")),
];

/// The built-in wikis, each a named list of `(title, markdown)` pages.
pub const BOOKS: [(&str, &[(&str, &str)]); 2] = [
    ("Cleanroom wiki", CLEANROOM_PAGES),
    ("3DO wiki", THREEDO_PAGES),
];

/// Where the project lives.
pub const REPO_URL: &str = "https://github.com/CrownParkComputing/cleanroom-3do";

/// The project documentation, as clickable links.
pub const LINKS: [(&str, &str); 5] = [
    (
        "Repository",
        "https://github.com/CrownParkComputing/cleanroom-3do",
    ),
    (
        "CLEAN-ROOM.md",
        "https://github.com/CrownParkComputing/cleanroom-3do/blob/main/CLEAN-ROOM.md",
    ),
    (
        "Introduction",
        "https://github.com/CrownParkComputing/cleanroom-3do/blob/main/docs/introduction.md",
    ),
    (
        "Derivation",
        "https://github.com/CrownParkComputing/cleanroom-3do/blob/main/docs/derivation.md",
    ),
    (
        "Ledger",
        "https://github.com/CrownParkComputing/cleanroom-3do/blob/main/docs/ledger.md",
    ),
];

// ---------------------------------------------------------------------------
// A small Markdown reader
//
// Enough of Markdown for the project's own documents: headings, paragraphs,
// bullets, fenced code, and inline bold, code and links. Nothing else, so
// nothing to get wrong.

/// A block of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A heading and its level (1 for `#`).
    Heading(usize, String),
    /// A run of text.
    Paragraph(String),
    /// A bulleted line.
    Bullet(String),
    /// A fenced code block, without its fences.
    Code(String),
    /// A horizontal rule.
    Rule,
    /// A table: its header row, then its data rows, cell by cell.
    Table(Vec<Vec<String>>),
}

/// A piece of a run of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    /// Plain text.
    Text(String),
    /// `**bold**`.
    Bold(String),
    /// `` `code` ``.
    Code(String),
    /// A `[label](url)` link.
    Link { label: String, url: String },
}

/// Split a document into blocks.
pub fn parse(markdown: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut code: Option<String> = None;
    // A table ends at the first line that is not one of its rows.
    let mut table_closed = true;

    for line in markdown.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            table_closed = true;
        }

        // Inside a fence, everything is code until the fence closes.
        if let Some(buffer) = code.as_mut() {
            if trimmed.starts_with("```") {
                out.push(Block::Code(std::mem::take(buffer)));
                code = None;
            } else {
                buffer.push_str(line);
                buffer.push('\n');
            }
            continue;
        }
        if trimmed.starts_with("```") {
            // A fence that opens right after a paragraph still ends it.
            flush_paragraph(&mut paragraph, &mut out);
            code = Some(String::new());
            continue;
        }

        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph, &mut out);
            continue;
        }
        if trimmed == "---" {
            flush_paragraph(&mut paragraph, &mut out);
            out.push(Block::Rule);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('#') {
            flush_paragraph(&mut paragraph, &mut out);
            let level = 1 + rest.chars().take_while(|c| *c == '#').count();
            let text = rest.trim_start_matches('#').trim().to_string();
            out.push(Block::Heading(level, text));
            continue;
        }
        if trimmed.starts_with('|') {
            flush_paragraph(&mut paragraph, &mut out);
            let cells: Vec<String> = trimmed
                .trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_string())
                .collect();
            // The |---|---| line under the header says nothing.
            let ruled = cells
                .iter()
                .all(|cell| !cell.is_empty() && cell.chars().all(|c| matches!(c, '-' | ':')));
            match out.last_mut() {
                Some(Block::Table(rows)) if !table_closed => {
                    if !ruled {
                        rows.push(cells);
                    }
                }
                _ => out.push(Block::Table(vec![cells])),
            }
            table_closed = false;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ") {
            flush_paragraph(&mut paragraph, &mut out);
            out.push(Block::Bullet(rest.trim().to_string()));
            continue;
        }
        paragraph.push(trimmed.to_string());
    }
    flush_paragraph(&mut paragraph, &mut out);
    if let Some(buffer) = code {
        // An unterminated fence still shows what it held.
        out.push(Block::Code(buffer));
    }
    out
}

/// A paragraph ends at the first blank line; its lines are joined with
/// spaces so a wrapped source line reads as one line in the app.
fn flush_paragraph(lines: &mut Vec<String>, out: &mut Vec<Block>) {
    if lines.is_empty() {
        return;
    }
    out.push(Block::Paragraph(lines.join(" ")));
    lines.clear();
}

/// Split a run of text into its inline pieces.
pub fn inline(text: &str) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    let mut plain = String::new();
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < bytes.len() {
        // An autolink: <https://example.test>
        if bytes[i] == '<' {
            if let Some((url, used)) = take_autolink(&bytes, i) {
                if !plain.is_empty() {
                    out.push(Inline::Text(std::mem::take(&mut plain)));
                }
                out.push(Inline::Link {
                    label: url.clone(),
                    url,
                });
                i += used;
                continue;
            }
        }
        // A link: [label](url)
        if bytes[i] == '[' {
            if let Some((label, url, used)) = take_link(&bytes, i) {
                if !plain.is_empty() {
                    out.push(Inline::Text(std::mem::take(&mut plain)));
                }
                out.push(Inline::Link { label, url });
                i += used;
                continue;
            }
        }
        // Bold: **text**
        if bytes[i] == '*' && bytes.get(i + 1) == Some(&'*') {
            if let Some((body, used)) = take_until(&bytes, i + 2, "**") {
                if !plain.is_empty() {
                    out.push(Inline::Text(std::mem::take(&mut plain)));
                }
                out.push(Inline::Bold(body));
                i += 2 + used;
                continue;
            }
        }
        // Code: `text`
        if bytes[i] == '`' {
            if let Some((body, used)) = take_until(&bytes, i + 1, "`") {
                if !plain.is_empty() {
                    out.push(Inline::Text(std::mem::take(&mut plain)));
                }
                out.push(Inline::Code(body));
                i += 1 + used;
                continue;
            }
        }
        plain.push(bytes[i]);
        i += 1;
    }

    if !plain.is_empty() {
        out.push(Inline::Text(plain));
    }
    out
}

/// Read a `[label](url)` link at `start`; returns the parts and the length.
fn take_link(chars: &[char], start: usize) -> Option<(String, String, usize)> {
    let mut i = start + 1;
    while i < chars.len() && chars[i] != ']' {
        if chars[i] == '\n' {
            return None;
        }
        i += 1;
    }
    if i >= chars.len() || chars.get(i + 1) != Some(&'(') {
        return None;
    }
    let label: String = chars[start + 1..i].iter().collect();
    let mut j = i + 2;
    while j < chars.len() && chars[j] != ')' {
        if chars[j] == '\n' {
            return None;
        }
        j += 1;
    }
    if j >= chars.len() {
        return None;
    }
    let url: String = chars[i + 2..j].iter().collect();
    Some((label, url, j + 1 - start))
}

/// Read an autolink `<https://...>` at `start`; returns the URL and length.
fn take_autolink(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut j = start + 1;
    while j < chars.len() && chars[j] != '>' {
        if chars[j] == '\n' || chars[j] == ' ' {
            return None;
        }
        j += 1;
    }
    if j >= chars.len() {
        return None;
    }
    let url: String = chars[start + 1..j].iter().collect();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return None;
    }
    Some((url, j + 1 - start))
}

/// Read up to the next `closer`, returning the text and the length taken.
fn take_until(chars: &[char], start: usize, closer: &str) -> Option<(String, usize)> {
    let close: Vec<char> = closer.chars().collect();
    let mut i = start;
    while i + close.len() <= chars.len() {
        if chars[i..i + close.len()] == close[..] {
            let body: String = chars[start..i].iter().collect();
            return Some((body, close.len() + (i - start)));
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// Opening a link
//
// egui's hyperlink reports the click; the browser is ours to open, because
// the front end is built without eframe's link feature.

/// Turn a link in a document into one a browser can open. The documents
/// link to each other by file name; the app resolves those against the
/// project's repository, where the same file can be read.
pub fn resolve(url: &str) -> String {
    if url.starts_with("https://") || url.starts_with("http://") {
        return url.to_string();
    }
    if url.starts_with("spec/") || url.starts_with("agents/") || url.starts_with("crates/") {
        return format!("{REPO_URL}/blob/main/{url}");
    }
    if url.ends_with(".md") {
        return format!("{REPO_URL}/blob/main/docs/{url}");
    }
    url.to_string()
}

/// Open a URL in the desktop's browser. True when the opener was started.
pub fn open_in_browser(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let started = std::process::Command::new("open").arg(url).spawn().is_ok();
    #[cfg(target_os = "windows")]
    let started = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn()
        .is_ok();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let started = std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .is_ok();
    started
}

// ---------------------------------------------------------------------------
// Drawing

/// The colour of a link, from the app's own text colours.
fn link_colour(ui: &egui::Ui) -> egui::Color32 {
    ui.visuals().hyperlink_color
}

/// Draw a document.
pub fn show(ui: &mut egui::Ui, markdown: &str) {
    for block in parse(markdown) {
        match block {
            Block::Heading(level, text) => {
                let size = match level {
                    1 => 26.0,
                    2 => 21.0,
                    3 => 18.0,
                    _ => 16.0,
                };
                ui.label(egui::RichText::new(text).size(size).strong());
                ui.add_space(8.0);
            }
            Block::Paragraph(text) => {
                show_inline(ui, &text);
                ui.add_space(10.0);
            }
            Block::Bullet(text) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("•"));
                    show_inline(ui, &text);
                });
                ui.add_space(4.0);
            }
            Block::Code(text) => {
                ui.code(text.trim_end());
                ui.add_space(10.0);
            }
            Block::Rule => {
                ui.separator();
                ui.add_space(6.0);
            }
            Block::Table(rows) => {
                // A reading column is narrow, so a row is set as a card: its
                // first cell as the name, the others under their headings.
                let Some((header, body)) = rows.split_first() else {
                    continue;
                };
                for row in body {
                    let mut cells = row.iter();
                    if let Some(name) = cells.next() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("▪").weak());
                            show_inline(ui, &format!("**{}**", name.replace("**", "")));
                        });
                    }
                    for (heading, cell) in header.iter().skip(1).zip(cells) {
                        if cell.is_empty() {
                            continue;
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(18.0);
                            ui.label(egui::RichText::new(format!("{heading}:")).weak());
                            show_inline(ui, cell);
                        });
                    }
                    ui.add_space(6.0);
                }
                ui.add_space(6.0);
            }
        }
    }
}

/// Draw a run of text, with its bold, code and link pieces kept apart.
fn show_inline(ui: &mut egui::Ui, text: &str) {
    let pieces = inline(text);
    if pieces.len() == 1 {
        if let Inline::Text(only) = &pieces[0] {
            ui.label(egui::RichText::new(only));
            return;
        }
    }
    ui.horizontal_wrapped(|ui| {
        for piece in pieces {
            match piece {
                Inline::Text(t) => {
                    ui.label(egui::RichText::new(t));
                }
                Inline::Bold(t) => {
                    ui.label(egui::RichText::new(t).strong());
                }
                Inline::Code(t) => {
                    ui.label(egui::RichText::new(t).monospace());
                }
                Inline::Link { label, url } => {
                    let href = resolve(&url);
                    let response = ui.add(egui::Hyperlink::from_label_and_url(
                        egui::RichText::new(label).color(link_colour(ui)),
                        href.clone(),
                    ));
                    if response.clicked() {
                        open_in_browser(&href);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_splits_headings_paragraphs_and_bullets() {
        let blocks = parse("# Title\n\nSome text\nwrapped over lines.\n\n- one\n- two\n");
        assert_eq!(
            blocks,
            vec![
                Block::Heading(1, "Title".to_string()),
                Block::Paragraph("Some text wrapped over lines.".to_string()),
                Block::Bullet("one".to_string()),
                Block::Bullet("two".to_string()),
            ]
        );
    }

    #[test]
    fn parse_reads_a_table_without_its_ruling_line() {
        let blocks = parse("| Disc | Sweep |\n|---|---|\n| Doom | clean |\n\nAfter.\n\n| A |\n");
        assert_eq!(
            blocks,
            vec![
                Block::Table(vec![
                    vec!["Disc".to_string(), "Sweep".to_string()],
                    vec!["Doom".to_string(), "clean".to_string()],
                ]),
                Block::Paragraph("After.".to_string()),
                Block::Table(vec![vec!["A".to_string()]]),
            ]
        );
    }

    #[test]
    fn parse_keeps_fenced_code_whole() {
        let blocks = parse("```sh\ncargo test\n```\n");
        assert_eq!(blocks, vec![Block::Code("cargo test\n".to_string())]);
    }

    #[test]
    fn parse_reads_heading_levels() {
        let blocks = parse("## Two\n\n### Three\n");
        assert_eq!(
            blocks,
            vec![
                Block::Heading(2, "Two".to_string()),
                Block::Heading(3, "Three".to_string()),
            ]
        );
    }

    #[test]
    fn inline_reads_bold_code_and_links() {
        let pieces = inline("a **bold** and `code` and [label](https://example.test/x) end");
        assert_eq!(
            pieces,
            vec![
                Inline::Text("a ".to_string()),
                Inline::Bold("bold".to_string()),
                Inline::Text(" and ".to_string()),
                Inline::Code("code".to_string()),
                Inline::Text(" and ".to_string()),
                Inline::Link {
                    label: "label".to_string(),
                    url: "https://example.test/x".to_string(),
                },
                Inline::Text(" end".to_string()),
            ]
        );
    }

    #[test]
    fn inline_leaves_an_unfinished_link_alone() {
        let pieces = inline("a [label] and more");
        assert_eq!(pieces, vec![Inline::Text("a [label] and more".to_string())]);
    }

    #[test]
    fn the_bundled_documents_carry_the_cleanroom_story() {
        for chip in ["ARM60", "CLIO", "MADAM", "DSPP"] {
            assert!(KNOWLEDGE_MD.contains(chip), "{chip} is missing");
        }
        assert!(CLEANROOM_MD.contains("Clean-room policy"));
        assert!(CLEANROOM_MD.contains("spec/authorities.md"));
    }

    #[test]
    fn a_relative_document_link_becomes_a_web_address() {
        assert_eq!(
            resolve("clean-room.md"),
            format!("{REPO_URL}/blob/main/docs/clean-room.md")
        );
        assert_eq!(
            resolve("spec/authorities.md"),
            format!("{REPO_URL}/blob/main/spec/authorities.md")
        );
        assert_eq!(
            resolve("https://example.test/notes"),
            "https://example.test/notes"
        );
    }

    #[test]
    fn the_links_point_at_the_project() {
        for (_, url) in LINKS {
            assert!(url.starts_with(REPO_URL), "{url} is not a project link");
        }
    }

    #[test]
    fn every_link_in_the_bundled_document_is_reachable_in_the_app() {
        for block in parse(KNOWLEDGE_MD) {
            let text = match block {
                Block::Paragraph(t) | Block::Bullet(t) => t,
                _ => continue,
            };
            for piece in inline(&text) {
                if let Inline::Link { url, .. } = piece {
                    let resolved = resolve(&url);
                    assert!(
                        resolved.starts_with("https://"),
                        "{url} did not resolve to an https URL: {resolved}"
                    );
                }
            }
        }
    }
}
