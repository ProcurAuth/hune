// SPDX-License-Identifier: MIT OR Apache-2.0
//! The id of a folder that the page makes from the name that an author types (22.17 rules 5 to 7).
//!
//! The functions are pure. The server makes no id: the page sends `{"id", "title"}`. The page and the tools use the
//! same rules, so the two give the same id for one name. The shared vectors `FE-211-folder-id.json` check this.

use crate::limits::MAX_FOLDER_ID_CHARS;

/// Why a name gives no usable id (22.17 rule 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderIdFault {
    /// The name has no character from `a` to `z` or from `0` to `9`, so the id is empty.
    NoId,
    /// The id has more than [`MAX_FOLDER_ID_CHARS`] characters. The value is its length.
    TooLong(usize),
}

impl FolderIdFault {
    /// The rule that the page shows, in one sentence.
    pub fn rule(self) -> String {
        match self {
            FolderIdFault::NoId => "the id of a folder needs one letter from a to z or one digit at least".to_owned(),
            FolderIdFault::TooLong(n) => {
                format!("the id of a folder has {MAX_FOLDER_ID_CHARS} characters at most; this id has {n}")
            }
        }
    }
}

/// The letters of `A` to `Z` that a Latin letter with an accent gives when the accent goes: the letter of the Unicode
/// normal form D (NFD) with its marks removed. `.` is a character that has no such letter. The table starts at
/// U+00C0 and ends at U+024F.
const LATIN_BASE: &str = "aaaaaa.ceeeeiiii.nooooo..uuuuy..aaaaaa.ceeeeiiii.nooooo..uuuuy.yaaaaaaccccccccdd..eeeeeeeeeegggggggghh..iiiiiiiii...jjkk.llllll....nnnnnn...oooooo..rrrrrrsssssssstttt..uuuuuuuuuuuuwwyyyzzzzzz.................................oo.............uu............................aaiioouuuuuuuuuu.aaaa....ggkkoooo..j...gg..nnaa....aaaaeeeeiiiioooorrrruuuusstt..hh......aaeeooooooooyy............................";

/// The same table for U+1E00 to U+1EFF.
const LATIN_ADDITIONAL_BASE: &str = "aabbbbbbccddddddddddeeeeeeeeeeffgghhhhhhhhhhiiiikkkkkkllllllllmmmmmmnnnnnnnnoooooooopppprrrrrrrrssssssssssttttttttuuuuuuuuuuvvvvwwwwwwwwwwxxxxyyzzzzzzhtwy......aaaaaaaaaaaaaaaaaaaaaaaaeeeeeeeeeeeeeeeeiiiioooooooooooooooooooooooouuuuuuuuuuuuuuyyyyyyyy......";

/// The letter that a character gives when its accent goes, or the character itself. The page does the same with
/// `normalize("NFD")` and the removal of the marks, so `\u{e9}` gives `e`.
fn without_accent(c: char) -> Option<char> {
    let code = c as u32;
    let (table, start) = match code {
        0xC0..=0x24F => (LATIN_BASE, 0xC0),
        0x1E00..=0x1EFF => (LATIN_ADDITIONAL_BASE, 0x1E00),
        _ => return Some(c),
    };
    table.as_bytes().get((code - start) as usize).map(|b| *b as char).filter(|b| *b != '.').or(Some(c))
}

/// Tells if a character is a combining mark of the Latin blocks (U+0300 to U+036F and the blocks for the marks of
/// letters and of symbols). The page removes each mark of Unicode. A mark of another script gives a `-` here, so a name
/// with such a mark after an ASCII letter can give another id.
fn is_combining_mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x1AB0..=0x1ACE | 0x1DC0..=0x1DFF | 0x20D0..=0x20F0 | 0xFE20..=0xFE2F)
}

/// The id of a folder from a name (22.17 rule 6). The name becomes lower case, and a letter with an accent gives its
/// letter with no accent (B814: `\u{c9}quipe` gives `equipe`). Each run of characters outside `a` to `z` and `0` to
/// `9` becomes one `-`, and the `-` at each end goes. The id matches `^[a-z0-9][a-z0-9-]{0,39}$`, or the function
/// refuses the name. It never cuts an id.
pub fn derive_folder_id(name: &str) -> Result<String, FolderIdFault> {
    let mut id = String::new();
    let mut gap = false;
    for c in name.to_lowercase().chars() {
        if is_combining_mark(c) {
            continue;
        }
        match without_accent(c) {
            Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit() => {
                if gap && !id.is_empty() {
                    id.push('-');
                }
                gap = false;
                id.push(c);
            }
            _ => gap = true,
        }
    }
    match id.chars().count() {
        0 => Err(FolderIdFault::NoId),
        n if n > MAX_FOLDER_ID_CHARS => Err(FolderIdFault::TooLong(n)),
        _ => Ok(id),
    }
}

/// Tells if a name matches a folder of the store (22.17 rule 6): the name in lower case equals the id or the title of
/// the folder in lower case.
pub fn name_matches_folder(name: &str, folder_id: &str, folder_title: &str) -> bool {
    let name = name.to_lowercase();
    name == folder_id.to_lowercase() || name == folder_title.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gives_an_id() {
        assert_eq!(derive_folder_id("Sales Alerts"), Ok("sales-alerts".to_owned()));
        assert_eq!(derive_folder_id("  --Orders / EU__team!! "), Ok("orders-eu-team".to_owned()));
        assert_eq!(derive_folder_id("a1"), Ok("a1".to_owned()));
        assert_eq!(derive_folder_id("\u{c9}quipe 7"), Ok("equipe-7".to_owned()));
        // B814: the accents go. A mark after its letter goes too, and a letter with no ASCII base is a gap.
        assert_eq!(
            derive_folder_id("\u{c9}quipe r\u{e9}seau & s\u{e9}curit\u{e9}"),
            Ok("equipe-reseau-securite".to_owned())
        );
        assert_eq!(derive_folder_id("e\u{301}te\u{301}"), Ok("ete".to_owned()));
        assert_eq!(derive_folder_id("a\u{df}b \u{1ec7}"), Ok("a-b-e".to_owned()));
    }

    #[test]
    fn a_name_that_gives_no_usable_id_is_refused() {
        assert_eq!(derive_folder_id(""), Err(FolderIdFault::NoId));
        assert_eq!(derive_folder_id("---"), Err(FolderIdFault::NoId));
        assert_eq!(derive_folder_id("\u{1f600}"), Err(FolderIdFault::NoId));
        assert_eq!(derive_folder_id(&"a".repeat(40)), Ok("a".repeat(40)));
        assert_eq!(derive_folder_id(&"a".repeat(41)), Err(FolderIdFault::TooLong(41)));
        assert!(FolderIdFault::TooLong(41).rule().contains("40"));
    }

    #[test]
    fn the_match_with_a_folder_ignores_the_case() {
        assert!(name_matches_folder("SALES", "sales", "Sales team"));
        assert!(name_matches_folder("sales team", "sales", "Sales Team"));
        assert!(!name_matches_folder("sales-team", "sales", "Sales Team"));
    }
}
