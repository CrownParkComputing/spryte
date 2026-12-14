// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! RETRO3DO_SCRIPT: `seconds:action[:argument]` entries separated by `;`.
//! The host clock starts when the launcher opens, and all actions due by a
//! frame run in time order. Malformed entries are ignored rather than
//! blocking the script.

/// Parse a script into sorted `(seconds, action)` pairs. The action keeps its
/// arguments verbatim, including any later colons.
pub fn parse_script(text: &str) -> Vec<(f32, String)> {
    let mut out: Vec<(f32, String)> = text
        .split(';')
        .filter_map(|entry| {
            let (at, action) = entry.trim().split_once(':')?;
            Some((at.trim().parse().ok()?, action.trim().to_string()))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Split an action into its verb and argument at the first colon.
pub fn split_action(action: &str) -> (&str, &str) {
    action.split_once(':').unwrap_or((action, ""))
}

/// The actions the automation interpreter understands.
pub const ACTIONS: [&str; 16] = [
    "shot", "case", "load", "lid", "esc", "pad", "release", "key", "click", "eject", "tray",
    "close", "power", "shutdown", "debug", "settings",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_sorts_timed_actions() {
        let parsed = parse_script("2:load:1;0.5:shot:open;bad:shot;1:pad:A;no-colon");
        assert_eq!(
            parsed,
            vec![
                (0.5, "shot:open".to_string()),
                (1.0, "pad:A".to_string()),
                (2.0, "load:1".to_string()),
            ]
        );
    }

    #[test]
    fn arguments_keep_later_colons() {
        assert_eq!(
            split_action("shot:name:with:colons"),
            ("shot", "name:with:colons")
        );
        assert_eq!(split_action("close"), ("close", ""));
        assert!(ACTIONS.contains(&"tray") && ACTIONS.contains(&"close"));
        assert!(ACTIONS.contains(&"power"), "a script can press POWER");
    }
}
