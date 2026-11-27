// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `document_parse` (16.16, 4.36, 4.38, 4.39, 4.41).
//!
//! Property: for any bytes, `validate` and `parse_folder_file` do not panic. A valid document
//! gives canonical bytes. `validate` on these bytes gives a valid document with the same bytes
//! and the same etag, the same uid and the same title. With the uid as the expected uid, the
//! result is the same. A valid folder file gives a title, and the canonical bytes of that title
//! parse again to the same title. The reader chain (4.42) does not panic. A document that
//! `read_stored` gives is a valid document of format 3 with the same canonical bytes at the second
//! pass. Its canonical form in the stored format reads again to the same document and the same
//! stored format.
#![no_main]

use libfuzzer_sys::fuzz_target;
use hune_core::document::{folder_file_bytes, parse_folder_file, read_stored, validate};

fuzz_target!(|data: &[u8]| {
    if let Ok(doc) = validate(data, None) {
        let again = validate(doc.bytes(), None).expect("the canonical bytes do not validate");
        assert_eq!(again.bytes(), doc.bytes(), "the canonical bytes change at the second pass");
        assert_eq!(again.etag(), doc.etag(), "the etag changes at the second pass");
        assert_eq!(again.uid(), doc.uid());
        assert_eq!(again.title(), doc.title());
        let located = validate(doc.bytes(), Some(doc.uid())).expect("the canonical bytes fail with their own uid");
        assert_eq!(located.bytes(), doc.bytes());
    }
    if let Ok(stored) = read_stored(data, None) {
        let again = validate(stored.doc.bytes(), None).expect("the upgraded bytes do not validate");
        assert_eq!(again.bytes(), stored.doc.bytes(), "the upgraded bytes change at the second pass");
        assert_eq!(again.etag(), stored.doc.etag());
        let own = stored.doc.bytes_in_format(stored.format).expect("the stored format has no canonical form");
        let back = read_stored(&own, None).expect("the canonical form of the stored format does not read");
        assert_eq!(back.format, stored.format);
        assert_eq!(back.doc, stored.doc, "the canonical form of the stored format changes the document");
    }
    if let Ok(folder) = parse_folder_file(data) {
        let bytes = folder_file_bytes(&folder.title);
        let again = parse_folder_file(&bytes).expect("the canonical folder file does not parse");
        assert_eq!(again, folder);
        assert_eq!(folder_file_bytes(&again.title), bytes);
    }
});
