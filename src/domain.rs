// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Serv8:CSI
// SPDX-License-Identifier: Apache-2.0

//! Pure domain logic for continual improvement.
//!
//! Two invariants are encoded here:
//!
//! 1. **The register rejects orphan ideas.** An entry without a named owner and
//!    an expected benefit is not accepted.
//! 2. **A drafted artefact is not active.** A proposed runbook or agent skill
//!    stays a draft until the governance promotion path activates it.
//!
//! See `DESIGN.md` section 5 and section 8.

use serv8::csi::contracts::ImprovementState;

/// Whether an improvement entry is admissible into the register.
pub fn entry_is_admissible(owner_sub: &str, expected_benefit: &str) -> bool {
    !owner_sub.trim().is_empty() && !expected_benefit.trim().is_empty()
}

/// Whether a realised return may be recorded.
pub fn admits_realised_return(state: ImprovementState) -> bool {
    matches!(state, ImprovementState::Completed)
}

/// A stable signature for a handling pattern.
///
/// The signature is what stops the scan producing a new finding every week for
/// the same pattern. It normalises case, collapses whitespace, and drops
/// request-specific identifiers so two tickets handled the same way group
/// together.
pub fn action_signature(action: &str) -> String {
    let mut out = String::with_capacity(action.len());
    let mut last_space = true;
    for ch in action.chars() {
        if ch.is_ascii_digit() {
            // A numeric identifier would make every instance distinct.
            continue;
        }
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        last_space = false;
        out.extend(ch.to_lowercase());
    }
    out.trim().to_string()
}

/// Whether a scan group crosses the repetition threshold.
pub fn meets_repetition_threshold(count: i32, threshold: i32) -> bool {
    threshold > 0 && count >= threshold
}

/// Whether a drafted artefact may execute.
///
/// Never. Activation is the governance promotion path, not a state this service
/// can reach on its own.
pub fn draft_is_active() -> bool {
    false
}

/// Whether a dismissed signature re-proposes itself.
///
/// It does not. Further occurrences keep counting against the dismissed finding,
/// so the ranking stays meaningful without nagging the improvement lead.
pub fn dismissed_reproposes() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_register_rejects_orphan_entries() {
        assert!(!entry_is_admissible("", "40 hours a month"));
        assert!(!entry_is_admissible("user-1", ""));
        assert!(!entry_is_admissible("  ", "40 hours a month"));
        assert!(entry_is_admissible("user-1", "40 hours a month"));
    }

    #[test]
    fn a_realised_return_only_follows_completion() {
        assert!(!admits_realised_return(ImprovementState::InProgress));
        assert!(!admits_realised_return(ImprovementState::Accepted));
        assert!(admits_realised_return(ImprovementState::Completed));
    }

    #[test]
    fn signatures_normalise_case_and_whitespace() {
        assert_eq!(action_signature("Reset Password"), "reset password");
        assert_eq!(action_signature("reset   password"), "reset password");
    }

    #[test]
    fn signatures_drop_identifiers() {
        // Two resets of different accounts share one signature.
        assert_eq!(
            action_signature("reset password for user 12345"),
            action_signature("reset password for user 67890")
        );
    }

    #[test]
    fn the_repetition_threshold_needs_a_value() {
        assert!(meets_repetition_threshold(5, 5));
        assert!(!meets_repetition_threshold(4, 5));
        assert!(!meets_repetition_threshold(100, 0));
    }

    #[test]
    fn a_draft_is_never_active() {
        assert!(!draft_is_active());
    }

    #[test]
    fn a_dismissed_signature_does_not_repropose() {
        assert!(!dismissed_reproposes());
    }
}
