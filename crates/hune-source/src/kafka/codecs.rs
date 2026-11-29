// SPDX-License-Identifier: MIT OR Apache-2.0
//! The decompressors of a record batch (8c.2, 8c.6). This file is the only file that names the
//! crates of the decompressors (16.18). Each decompression stops when the output reaches the cap.

/// The codec of a batch, from the bits 0 to 2 of its attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// gzip.
    Gzip,
    /// snappy, in the frame form of the Java client or in the plain form.
    Snappy,
    /// LZ4, in the LZ4 frame format.
    Lz4,
    /// zstd.
    Zstd,
}

impl Codec {
    /// Gives the codec of the attribute bits 1 to 4, or `None` for another number.
    pub fn from_attributes(bits: i16) -> Option<Codec> {
        match bits {
            1 => Some(Codec::Gzip),
            2 => Some(Codec::Snappy),
            3 => Some(Codec::Lz4),
            4 => Some(Codec::Zstd),
            _ => None,
        }
    }

    /// Gives the name of the codec, for a fixed message.
    pub fn name(self) -> &'static str {
        match self {
            Codec::Gzip => "gzip",
            Codec::Snappy => "snappy",
            Codec::Lz4 => "lz4",
            Codec::Zstd => "zstd",
        }
    }
}

/// The fault of a decompression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError {
    /// The build has no decompressors: the cargo feature `kafka-codecs` is off.
    Disabled,
    /// The output reached the cap.
    Limit,
    /// The input is not valid for the codec.
    Corrupt,
}

/// Decompresses `input`. The output holds `cap` bytes at most.
///
/// # Errors
///
/// [`CodecError`].
#[cfg(not(feature = "kafka-codecs"))]
pub fn decompress(_codec: Codec, _input: &[u8], _cap: usize) -> Result<Vec<u8>, CodecError> {
    Err(CodecError::Disabled)
}

/// Decompresses `input`. The output holds `cap` bytes at most. A bomb gives [`CodecError::Limit`].
///
/// # Errors
///
/// [`CodecError`].
#[cfg(feature = "kafka-codecs")]
pub fn decompress(codec: Codec, input: &[u8], cap: usize) -> Result<Vec<u8>, CodecError> {
    match codec {
        Codec::Gzip => real::gzip(input, cap),
        Codec::Snappy => real::snappy(input, cap),
        Codec::Lz4 => real::lz4(input, cap),
        Codec::Zstd => real::zstd(input, cap),
    }
}

#[cfg(feature = "kafka-codecs")]
mod real {
    use std::io::Read;

    use super::CodecError;

    /// The magic of the snappy frame form of the Java client (xerial): `\x82SNAPPY\0`.
    pub(super) const XERIAL_MAGIC: [u8; 8] = [0x82, b'S', b'N', b'A', b'P', b'P', b'Y', 0];

    /// The size of the header of the xerial frame form: the magic, the version and the compatible version.
    const XERIAL_HEADER: usize = 16;

    /// The window that a zstd decoder accepts at least, as the format asks: 8 MiB.
    const ZSTD_MIN_WINDOW: u64 = 8 * 1024 * 1024;

    /// The table of the CRC-32 of gzip (the reflected polynomial 0xEDB88320).
    const CRC_TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = i as u32;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                bit += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };

    pub(super) fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in data {
            crc = (crc >> 8) ^ CRC_TABLE[usize::from((crc as u8) ^ b)];
        }
        !crc
    }

    /// The size of the first allocation of [`read_capped`] and of each read.
    const READ_CHUNK: usize = 16 * 1024;

    /// Reads a stream up to `cap` bytes. One more byte than the cap is a bomb.
    ///
    /// The buffer grows by doubling, but its capacity never passes `cap`: a stream of `cap` bytes holds
    /// no spare room that doubles the size of the output.
    pub(super) fn read_capped(mut reader: impl Read, cap: usize) -> Result<Vec<u8>, CodecError> {
        let mut out: Vec<u8> = Vec::with_capacity(cap.min(READ_CHUNK));
        let mut chunk = [0u8; READ_CHUNK];
        loop {
            let n = match reader.read(&mut chunk) {
                Ok(0) => return Ok(out),
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(CodecError::Corrupt),
            };
            let need = out.len() + n;
            if need > cap {
                return Err(CodecError::Limit);
            }
            if need > out.capacity() {
                let target = out.capacity().saturating_mul(2).max(need).min(cap);
                out.reserve_exact(target - out.len());
            }
            out.extend_from_slice(&chunk[..n]);
        }
    }

    /// Finds the end of the gzip header (RFC 1952): the ten fixed bytes and the optional parts.
    fn gzip_header_len(input: &[u8]) -> Option<usize> {
        if input.len() < 10 || input[0] != 0x1f || input[1] != 0x8b || input[2] != 8 {
            return None;
        }
        let flags = input[3];
        if flags & 0xe0 != 0 {
            return None;
        }
        let mut pos = 10usize;
        if flags & 0x04 != 0 {
            let len = usize::from(u16::from_le_bytes([*input.get(pos)?, *input.get(pos + 1)?]));
            pos = pos.checked_add(2 + len)?;
        }
        for bit in [0x08, 0x10] {
            if flags & bit != 0 {
                let end = input.get(pos..)?.iter().position(|b| *b == 0)?;
                pos += end + 1;
            }
        }
        if flags & 0x02 != 0 {
            pos = pos.checked_add(2)?;
        }
        (pos <= input.len()).then_some(pos)
    }

    /// One gzip member: the header, a raw deflate stream, and the trailer with the CRC-32 and the size.
    /// The size of the trailer gives the output buffer: a size above the cap is the limit before the
    /// inflate, and the buffer never grows. A stream with more or fewer bytes than the size is a fault.
    pub(super) fn gzip(input: &[u8], cap: usize) -> Result<Vec<u8>, CodecError> {
        let start = gzip_header_len(input).ok_or(CodecError::Corrupt)?;
        if input.len() < start + 8 {
            return Err(CodecError::Corrupt);
        }
        let (deflate, trailer) = input[start..].split_at(input.len() - start - 8);
        let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
        let size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        if size > cap {
            // The trailer gives a size above the cap, or the member is cut and the size is not a size. A
            // buffer of `cap + 1` bytes tells the two cases apart: a full buffer is the limit, and a stream
            // that ends before is a fault.
            let mut probe = vec![0u8; cap.saturating_add(1)];
            return match miniz_oxide::inflate::decompress_slice_iter_to_slice(
                &mut probe,
                std::iter::once(deflate),
                false,
                false,
            ) {
                Ok(n) if n > cap => Err(CodecError::Limit),
                Err(miniz_oxide::inflate::TINFLStatus::HasMoreOutput) => Err(CodecError::Limit),
                _ => Err(CodecError::Corrupt),
            };
        }
        let mut out = vec![0u8; size];
        let written =
            miniz_oxide::inflate::decompress_slice_iter_to_slice(&mut out, std::iter::once(deflate), false, false)
                .map_err(|_| CodecError::Corrupt)?;
        if written != size || crc != crc32(&out) {
            return Err(CodecError::Corrupt);
        }
        Ok(out)
    }

    /// The decoded length of one raw snappy block, from its header.
    fn snappy_len(block: &[u8]) -> Result<usize, CodecError> {
        snap::raw::decompress_len(block).map_err(|_| CodecError::Corrupt)
    }

    /// Decodes one raw snappy block into the end of `out`, which holds the room for it.
    fn snappy_block(block: &[u8], out: &mut Vec<u8>, len: usize) -> Result<(), CodecError> {
        let at = out.len();
        out.resize(at + len, 0);
        let n = snap::raw::Decoder::new().decompress(block, &mut out[at..]).map_err(|_| CodecError::Corrupt)?;
        if n != len {
            return Err(CodecError::Corrupt);
        }
        Ok(())
    }

    /// The blocks of the frame form of the Java client: a 4-byte length and a raw block each.
    fn xerial_blocks(input: &[u8]) -> Result<Vec<&[u8]>, CodecError> {
        let mut rest = input.get(XERIAL_HEADER..).ok_or(CodecError::Corrupt)?;
        let mut blocks = Vec::new();
        while !rest.is_empty() {
            let (len, tail) = rest.split_first_chunk::<4>().ok_or(CodecError::Corrupt)?;
            let len = usize::try_from(u32::from_be_bytes(*len)).map_err(|_| CodecError::Corrupt)?;
            if len > tail.len() {
                return Err(CodecError::Corrupt);
            }
            blocks.push(&tail[..len]);
            rest = &tail[len..];
        }
        Ok(blocks)
    }

    /// Snappy in the frame form of the Java client (blocks of a 4-byte length and a raw block) or plain.
    /// The headers of the blocks give the whole length first: a length above the cap is the limit, and
    /// the output buffer has the exact size, so it never grows past the cap.
    pub(super) fn snappy(input: &[u8], cap: usize) -> Result<Vec<u8>, CodecError> {
        let blocks = if input.starts_with(&XERIAL_MAGIC) { xerial_blocks(input)? } else { vec![input] };
        let mut total = 0usize;
        let mut lens = Vec::with_capacity(blocks.len());
        for block in &blocks {
            let len = snappy_len(block)?;
            total = total.checked_add(len).ok_or(CodecError::Limit)?;
            if total > cap {
                return Err(CodecError::Limit);
            }
            lens.push(len);
        }
        let mut out = Vec::with_capacity(total);
        for (block, len) in blocks.iter().zip(lens) {
            snappy_block(block, &mut out, len)?;
        }
        Ok(out)
    }

    /// The LZ4 frame format.
    pub(super) fn lz4(input: &[u8], cap: usize) -> Result<Vec<u8>, CodecError> {
        read_capped(lz4_flex::frame::FrameDecoder::new(input), cap)
    }

    /// Zstd. The window of the frame is bounded: a frame with a larger window is refused.
    pub(super) fn zstd(input: &[u8], cap: usize) -> Result<Vec<u8>, CodecError> {
        let window = (cap as u64).clamp(ZSTD_MIN_WINDOW, ruzstd::decoding::DEFAULT_MAX_WINDOW_SIZE);
        let decoder = ruzstd::decoding::StreamingDecoder::new_with_max_window_size(input, window)
            .map_err(|_| CodecError::Corrupt)?;
        read_capped(decoder, cap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codec_of_the_attribute_bits() {
        assert_eq!(Codec::from_attributes(1), Some(Codec::Gzip));
        assert_eq!(Codec::from_attributes(2), Some(Codec::Snappy));
        assert_eq!(Codec::from_attributes(3), Some(Codec::Lz4));
        assert_eq!(Codec::from_attributes(4), Some(Codec::Zstd));
        for bits in [0, 5, 6, 7, -1] {
            assert_eq!(Codec::from_attributes(bits), None);
        }
        assert_eq!(Codec::Zstd.name(), "zstd");
    }

    #[cfg(not(feature = "kafka-codecs"))]
    #[test]
    fn a_build_without_the_feature_refuses_each_codec() {
        for c in [Codec::Gzip, Codec::Snappy, Codec::Lz4, Codec::Zstd] {
            assert_eq!(decompress(c, &[1, 2, 3], 100), Err(CodecError::Disabled));
        }
    }

    #[cfg(feature = "kafka-codecs")]
    #[test]
    fn l2_10_the_buffer_of_a_capped_read_never_passes_the_cap() {
        // A stream that fills the cap exactly: the doubling of a plain `Vec` ends above the cap.
        for (len, cap) in [(5_000usize, 5_000usize), (1_000_000, 1_000_000), (70_000, 100_000), (0, 10), (1, 1)] {
            let data = vec![7u8; len];
            let out = super::real::read_capped(&data[..], cap).unwrap();
            assert_eq!(out, data);
            assert!(out.capacity() <= cap + 1, "len {len} cap {cap}: capacity {}", out.capacity());
        }
        // One byte above the cap is a bomb.
        assert_eq!(super::real::read_capped(&[7u8; 5_001][..], 5_000), Err(CodecError::Limit));
        assert_eq!(super::real::read_capped(&vec![7u8; 1_000_000][..], 10), Err(CodecError::Limit));
    }

    /// The vectors come from the tools `gzip` and `zstd`, and from blocks written by hand from the
    /// formats of snappy and LZ4. Lot E checks the codecs against real brokers (KF14).
    #[cfg(feature = "kafka-codecs")]
    mod real {
        use super::*;

        const GZIP_PLAIN: &str =
            "1f8b08000000000002ffcb48cdc9c957c84e4ccb4ed451c8c0c151543030343236313533b7b00400e1b038c531000000";
        const GZIP_NAMED: &str = "1f8b080883900b6b02036e616d652e74787400cb48cdc9c957c84e4ccb4ed451c8c0c151543030343236313533b7b00400e1b038c531000000";
        const GZIP_BOMB: &str = "1f8b08000000000002ffedc13101000000c2a0f54f6d0d0fa00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000008057037d9511d4a0860100";
        const GZIP_BADCRC: &str =
            "1f8b08000000000002ffcb48cdc9c957c84e4ccb4ed451c8c0c151543030343236313533b7b00400e0b038c531000000";
        const ZSTD_STREAM: &str =
            "28b52ffd0458fd0000c868656c6c6f206b61666b612c20212030313233343536373839010000ce2f694ddf36";
        const ZSTD_BOMB: &str = "28b52ffd045855000010000001009b8639c002db234ef3";
        const ZSTD_LONGWINDOW: &str = "28b52ffd04a05d00002061626361010025aa8e082bac9d8f";
        const SNAPPY_RAW_LITERAL: &str =
            "31c068656c6c6f206b61666b612c2068656c6c6f206b61666b612c2068656c6c6f206b61666b61212030313233343536373839";
        const SNAPPY_RAW_COPY: &str = "0c08616263220300";
        const SNAPPY_XERIAL_TWO_BLOCKS: &str = "82534e415050590000000001000000010000003331c068656c6c6f206b61666b612c2068656c6c6f206b61666b612c2068656c6c6f206b61666b61212030313233343536373839000000080c08616263220300";
        const SNAPPY_BOMB_HEADER: &str = "80ade2040078";
        const LZ4_RAW_BLOCK: &str = "04224d186040823100008068656c6c6f206b61666b612c2068656c6c6f206b61666b612c2068656c6c6f206b61666b6121203031323334353637383900000000";
        const LZ4_COMPRESSED_BLOCK: &str = "04224d186040820b0000001f61010001505a5a5a5a5a00000000";
        const LZ4_BOMB: &str = "04224d18604082160000001f610100ffffffffffffffffffffffb0505a5a5a5a5a160000001f610100ffffffffffffffffffffffb0505a5a5a5a5a00000000";
        const LZ4_TWO_BLOCKS: &str = "04224d186040820600008068656c6c6f2005000080776f726c6400000000";
        const LZ4_BAD_HEADER_CHECKSUM: &str = "04224d1860407d3100008068656c6c6f206b61666b612c2068656c6c6f206b61666b612c2068656c6c6f206b61666b6121203031323334353637383900000000";
        const PLAIN: &[u8] = b"hello kafka, hello kafka, hello kafka! 0123456789";

        fn hex(s: &str) -> Vec<u8> {
            (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
        }

        const CAP: usize = 1 << 20;

        #[test]
        fn gzip_reads_a_member_with_and_without_the_optional_header_parts() {
            assert_eq!(decompress(Codec::Gzip, &hex(GZIP_PLAIN), CAP).unwrap(), PLAIN);
            // The file name is in the header (the flag FNAME), made by the tool gzip.
            assert_eq!(decompress(Codec::Gzip, &hex(GZIP_NAMED), CAP).unwrap(), PLAIN);
        }

        #[test]
        fn gzip_refuses_a_wrong_crc_a_cut_member_and_a_bad_header() {
            assert_eq!(decompress(Codec::Gzip, &hex(GZIP_BADCRC), CAP), Err(CodecError::Corrupt));
            let whole = hex(GZIP_PLAIN);
            for cut in 0..whole.len() {
                assert_eq!(decompress(Codec::Gzip, &whole[..cut], CAP), Err(CodecError::Corrupt), "cut {cut}");
            }
            let mut bad = whole.clone();
            bad[2] = 7;
            assert_eq!(decompress(Codec::Gzip, &bad, CAP), Err(CodecError::Corrupt));
            let mut reserved = whole.clone();
            reserved[3] = 0x20;
            assert_eq!(decompress(Codec::Gzip, &reserved, CAP), Err(CodecError::Corrupt));
            assert_eq!(decompress(Codec::Gzip, &[], CAP), Err(CodecError::Corrupt));
        }

        #[test]
        fn zstd_reads_a_frame_with_no_content_size() {
            assert_eq!(decompress(Codec::Zstd, &hex(ZSTD_STREAM), CAP).unwrap(), PLAIN);
            let whole = hex(ZSTD_STREAM);
            for cut in 0..whole.len() - 1 {
                assert_eq!(decompress(Codec::Zstd, &whole[..cut], CAP), Err(CodecError::Corrupt), "cut {cut}");
            }
        }

        #[test]
        fn zstd_refuses_a_frame_with_a_window_above_the_bound() {
            // The frame declares a window of 1 GiB.
            assert_eq!(decompress(Codec::Zstd, &hex(ZSTD_LONGWINDOW), CAP), Err(CodecError::Corrupt));
        }

        #[test]
        fn snappy_reads_the_raw_form_and_the_framing_of_the_java_client() {
            assert_eq!(decompress(Codec::Snappy, &hex(SNAPPY_RAW_LITERAL), CAP).unwrap(), PLAIN);
            assert_eq!(decompress(Codec::Snappy, &hex(SNAPPY_RAW_COPY), CAP).unwrap(), b"abcabcabcabc");
            let mut both = PLAIN.to_vec();
            both.extend_from_slice(b"abcabcabcabc");
            assert_eq!(decompress(Codec::Snappy, &hex(SNAPPY_XERIAL_TWO_BLOCKS), CAP).unwrap(), both);
        }

        #[test]
        fn snappy_refuses_a_cut_block_and_a_bad_framing() {
            let framed = hex(SNAPPY_XERIAL_TWO_BLOCKS);
            for cut in 16..framed.len() {
                let r = decompress(Codec::Snappy, &framed[..cut], CAP);
                // A cut at a block border gives the first blocks: all other cuts are faults.
                if cut != 16 && cut != 16 + 4 + 51 {
                    assert!(r.is_err(), "cut {cut}");
                }
            }
            // A header with a magic and fewer than 16 bytes.
            assert_eq!(decompress(Codec::Snappy, &framed[..12], CAP), Err(CodecError::Corrupt));
            // A block length above the bytes left.
            let mut bad = framed.clone();
            bad[16..20].copy_from_slice(&1000u32.to_be_bytes());
            assert_eq!(decompress(Codec::Snappy, &bad, CAP), Err(CodecError::Corrupt));
            // A raw block with a header that does not fit the data.
            assert_eq!(decompress(Codec::Snappy, &[5, 0x04, b'a'], CAP), Err(CodecError::Corrupt));
        }

        #[test]
        fn lz4_reads_the_frame_format_with_raw_and_compressed_blocks() {
            assert_eq!(decompress(Codec::Lz4, &hex(LZ4_RAW_BLOCK), CAP).unwrap(), PLAIN);
            // 'a', a match of 20 bytes at the offset 1, and the last literals `ZZZZZ`.
            let mut want = vec![b'a'; 21];
            want.extend_from_slice(b"ZZZZZ");
            assert_eq!(decompress(Codec::Lz4, &hex(LZ4_COMPRESSED_BLOCK), CAP).unwrap(), want);
            assert_eq!(decompress(Codec::Lz4, &hex(LZ4_TWO_BLOCKS), CAP).unwrap(), b"hello world");
        }

        #[test]
        fn lz4_refuses_a_bad_header_checksum_and_cut_frames() {
            assert_eq!(decompress(Codec::Lz4, &hex(LZ4_BAD_HEADER_CHECKSUM), CAP), Err(CodecError::Corrupt));
            let whole = hex(LZ4_RAW_BLOCK);
            // A cut inside the frame header or before the first block gives no byte at all: the batch
            // decoder then finds that the records are missing. A cut inside a block is a fault.
            for cut in 0..whole.len() - 4 {
                match decompress(Codec::Lz4, &whole[..cut], CAP) {
                    Ok(out) => assert!(out.is_empty() && cut <= 11, "cut {cut}"),
                    Err(e) => assert_eq!(e, CodecError::Corrupt, "cut {cut}"),
                }
            }
            assert_eq!(decompress(Codec::Lz4, b"not an lz4 frame at all", CAP), Err(CodecError::Corrupt));
        }

        #[test]
        fn a_bomb_stops_at_the_cap_for_each_codec() {
            // 100,000 zero bytes of gzip and zstd, 6,012 bytes of two LZ4 blocks, 10,000,000 bytes of a
            // snappy header. The cap is 5,000 bytes.
            assert_eq!(decompress(Codec::Gzip, &hex(GZIP_BOMB), 5000), Err(CodecError::Limit));
            assert_eq!(decompress(Codec::Zstd, &hex(ZSTD_BOMB), 5000), Err(CodecError::Limit));
            assert_eq!(decompress(Codec::Lz4, &hex(LZ4_BOMB), 5000), Err(CodecError::Limit));
            assert_eq!(decompress(Codec::Snappy, &hex(SNAPPY_BOMB_HEADER), 5000), Err(CodecError::Limit));
            // The same data passes a cap that holds it, and the cap is exact.
            assert_eq!(decompress(Codec::Gzip, &hex(GZIP_BOMB), 100_000).unwrap().len(), 100_000);
            assert_eq!(decompress(Codec::Gzip, &hex(GZIP_BOMB), 99_999), Err(CodecError::Limit));
            assert_eq!(decompress(Codec::Zstd, &hex(ZSTD_BOMB), 100_000).unwrap().len(), 100_000);
            assert_eq!(decompress(Codec::Zstd, &hex(ZSTD_BOMB), 99_999), Err(CodecError::Limit));
            assert_eq!(decompress(Codec::Lz4, &hex(LZ4_BOMB), 6012).unwrap().len(), 6012);
            assert_eq!(decompress(Codec::Lz4, &hex(LZ4_BOMB), 6011), Err(CodecError::Limit));
        }

        #[test]
        fn l2_10_the_buffers_of_gzip_and_snappy_never_pass_the_cap() {
            use super::super::real::{XERIAL_MAGIC, crc32, gzip, snappy};
            // A gzip member of 1,000,000 zeros: the header, the raw deflate stream, the CRC-32 and the size.
            let plain = vec![0u8; 1_000_000];
            let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
            gz.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&plain, 6));
            gz.extend_from_slice(&crc32(&plain).to_le_bytes());
            gz.extend_from_slice(&(plain.len() as u32).to_le_bytes());
            let out = gzip(&gz, 1_000_000).unwrap();
            assert_eq!(out, plain);
            assert!(out.capacity() <= 1_000_001, "gzip: capacity {}", out.capacity());
            // The size of the trailer above the cap is the limit, before the inflate.
            assert_eq!(gzip(&gz, 999_999), Err(CodecError::Limit));
            // A trailer that gives a smaller size than the stream is a fault.
            let mut short = gz.clone();
            let n = short.len();
            short[n - 4..].copy_from_slice(&999_000u32.to_le_bytes());
            assert_eq!(gzip(&short, 1_000_000), Err(CodecError::Corrupt));
            // Snappy in the frame of the Java client: four blocks of 250,000 bytes.
            let mut xerial = XERIAL_MAGIC.to_vec();
            xerial.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1]);
            for _ in 0..4 {
                let block = snap::raw::Encoder::new().compress_vec(&plain[..250_000]).unwrap();
                xerial.extend_from_slice(&(block.len() as u32).to_be_bytes());
                xerial.extend_from_slice(&block);
            }
            let out = snappy(&xerial, 1_000_000).unwrap();
            assert_eq!(out.len(), 1_000_000);
            assert!(out.capacity() <= 1_000_001, "snappy: capacity {}", out.capacity());
            assert_eq!(snappy(&xerial, 999_999), Err(CodecError::Limit));
            // Plain snappy: one block.
            let raw = snap::raw::Encoder::new().compress_vec(&plain).unwrap();
            let out = snappy(&raw, 1_000_000).unwrap();
            assert!(out.capacity() <= 1_000_001, "plain snappy: capacity {}", out.capacity());
        }

        #[test]
        fn random_bytes_never_panic_in_any_decoder() {
            // A small deterministic generator: the test needs no random source.
            let mut x = 0x9E37_79B9_7F4A_7C15u64;
            for len in 0..200usize {
                let bytes: Vec<u8> = (0..len)
                    .map(|_| {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        x as u8
                    })
                    .collect();
                for c in [Codec::Gzip, Codec::Snappy, Codec::Lz4, Codec::Zstd] {
                    let _ = decompress(c, &bytes, 4096);
                }
            }
        }
    }
}
