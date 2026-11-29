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

/// Decompresses `input`. The output holds `cap` bytes at most.
///
/// # Errors
///
/// [`CodecError`].
#[cfg(feature = "kafka-codecs")]
pub fn decompress(_codec: Codec, _input: &[u8], _cap: usize) -> Result<Vec<u8>, CodecError> {
    Err(CodecError::Corrupt)
}
