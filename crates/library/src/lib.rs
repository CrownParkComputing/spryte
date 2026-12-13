// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! The acceptance list: the 3DO's commercial library, measured.
//!
//! Authority: CLEAN-ROOM.md, section 6 ("Two profiles, one codebase");
//! docs/compatibility.md, "What working means for a title"; SCOPE.md, C7.
//!
//! The corpus says nothing about how a host measures a title, so everything
//! below is this project's own policy, recorded in spec/ledger.toml. None of
//! it decides what the hardware does. It decides two things: what a claim in
//! the compatibility table has to be backed by, and how a measured run is
//! turned into that backing.
//!
//! The rule the table rests on: a cell is filled from a measurement or it is
//! blank. No cell is ever an expectation. A title that has not been run says
//! so, and says why.

pub mod catalog;
pub mod compare;
pub mod digest;
pub mod record;
pub mod runner;
pub mod table;
