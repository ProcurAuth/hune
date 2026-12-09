// SPDX-License-Identifier: MIT OR Apache-2.0
//! The texts of the test sends (28.10 rules 5 and 6).
//!
//! The renderer of the message of a row is in `hune_core::alert::message`, because the page and the tests share it.
//! This module gives the two texts that the routes of the test need:
//!
//! - [`BOT_TEST_TEXT`]: the fixed text of the test of the page of a bot (28.10 rule 5);
//! - [`test_text`]: the real message of the draft of an alert with the word `TEST` (28.10 rule 6).

use hune_core::alert::Alert;
use hune_core::alert::message::{ChannelType, Keys, alert_test_text};
use hune_core::time::UtcMillis;

pub use hune_core::alert::message::BOT_TEST_TEXT;

/// The text of the test of the alert editor for a channel of the type `channel_type` (28.10 rule 6): the Message and
/// the Line of `alert` with the word `TEST`, the level `warning`, the step `1 of <n>` and one sample series. `keys`
/// gives `alerting.public_url` for the link, and `at` is the time of the request for `since` and `at`. A Message gets
/// the prefix `[TEST] `.
///
/// The text is never cut. A text above the limit of the type is given as it is: the client refuses it with the class
/// `text_too_long` and makes no request (28.3 rule 31). The route checks the draft with 28.3 rules 22 and 27 first, so
/// this case is a code fault.
pub fn test_text(alert: &Alert, channel_type: ChannelType, keys: &Keys<'_>, at: UtcMillis) -> String {
    alert_test_text(alert, channel_type, keys, at).unwrap_or_else(|too_long| too_long.text)
}
