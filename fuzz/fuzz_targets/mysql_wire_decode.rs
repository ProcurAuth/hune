// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fuzz target `mysql_wire_decode` (16.16, 8e.4, 8e.7, 8e.17).
//!
//! The first byte of the input selects a reader, and the rest is its input.
//!
//! - 0: the initial handshake of the server.
//! - 1: the OK packet and the end marker of a result set.
//! - 2: the ERR packet.
//! - 3: a column definition.
//! - 4: the first packet of an answer (OK, ERR, request for a local file, or the column count).
//! - 5: the first packet of the answer to `COM_STMT_PREPARE`.
//! - 6: a login reply of the server (OK, ERR, more data, or a switch of plugin).
//! - 7: a text row. The next byte is the column count.
//! - 8: a binary row. The next byte is the column count `n`, the next `n` bytes are the type codes, and the
//!   next byte gives the flags of all columns (bit 0: unsigned, bit 1: charset 63). The rest is the row.
//! - 9: the packet reader: the rest is a byte stream of packet headers and bodies, with a cap of 64 KiB.
//!
//! Property: no input makes a reader panic or loop, a reader gives the same result in two runs, and no
//! length field of the input makes an allocation above the bytes of the input or above the cap.
#![no_main]

use hune_source::mysql_wire::{
    Assembler, Column, is_end_marker, parse_auth_reply, parse_binary_row, parse_column, parse_end, parse_err,
    parse_head, parse_initial, parse_ok, parse_prepare_ok, parse_text_row,
};
use libfuzzer_sys::fuzz_target;

/// The cap of the packet reader in the fuzz run.
const CAP: usize = 64 * 1024;

fn twice<T: std::fmt::Debug>(f: impl Fn() -> T) {
    let a = format!("{:?}", f());
    let b = format!("{:?}", f());
    assert_eq!(a, b, "a reader is not deterministic");
}

/// Reads packets from a byte stream as the connection does: the header, the cap check, then the body.
fn packets(mut rest: &[u8]) {
    let mut seq = 0u8;
    loop {
        let mut asm = Assembler::new(CAP, seq);
        let mut total = 0usize;
        loop {
            let Some(h) = rest.get(..4) else { return };
            let len = match asm.header([h[0], h[1], h[2], h[3]]) {
                Ok(len) => len,
                Err(_) => return,
            };
            total += len;
            assert!(total <= CAP, "the reader accepted a message above its cap");
            rest = &rest[4..];
            let Some(_) = rest.get(..len) else { return };
            rest = &rest[len..];
            if !Assembler::more(len) {
                break;
            }
        }
        seq = asm.seq();
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    match mode % 10 {
        0 => twice(|| parse_initial(rest)),
        1 => {
            twice(|| parse_ok(rest));
            twice(|| (is_end_marker(rest), parse_end(rest)));
        }
        2 => twice(|| parse_err(rest)),
        3 => twice(|| parse_column(rest)),
        4 => twice(|| parse_head(rest)),
        5 => twice(|| parse_prepare_ok(rest)),
        6 => twice(|| parse_auth_reply(rest).map(|r| format!("{r:?}"))),
        7 => {
            let Some((&n, row)) = rest.split_first() else { return };
            twice(|| parse_text_row(row, usize::from(n)));
        }
        8 => {
            let Some((&n, rest)) = rest.split_first() else { return };
            let n = usize::from(n);
            let (Some(types), Some(&flags)) = (rest.get(..n), rest.get(n)) else { return };
            let row = &rest[n + 1..];
            let columns: Vec<Column> = types
                .iter()
                .map(|&type_code| Column {
                    name: "c".to_owned(),
                    charset: if flags & 2 != 0 { 63 } else { 45 },
                    length: 64,
                    type_code,
                    flags: if flags & 1 != 0 { 32 } else { 0 },
                    decimals: 0,
                })
                .collect();
            twice(|| parse_binary_row(row, &columns).map(|v| format!("{v:?}")));
        }
        _ => packets(rest),
    }
});
