// SPDX-License-Identifier: MIT OR Apache-2.0
//! The primitive codec of the Kafka wire protocol (8c.4, 8c.5, 8c.7).
//!
//! All integers are big-endian. A string has an int16 length, and a byte block has an int32 length.
//! The length -1 means `null` where the field is nullable. A record uses the unsigned varint, the
//! zig-zag varint and the zig-zag varlong, each with a size cap of 10 bytes.
//!
//! Each reader function is total: it never panics, and it never allocates for a count that the
//! bytes left cannot hold. The writer never fails in the middle: it keeps an error flag, and
//! [`Writer::finish`] gives the error.
//!
//! The constant [`API_KEYS`] is the closed list of the API keys that the code can send (8c.5). The
//! policy check of 16.18 reads it.

use std::fmt;

/// The API keys of the requests of 8c.5, and no other: ApiVersions, SaslHandshake, SaslAuthenticate,
/// Metadata, ListOffsets, Fetch, FindCoordinator, OffsetFetch and DescribeGroups.
pub const API_KEYS: [i16; 9] = [18, 17, 36, 3, 2, 1, 10, 9, 15];

/// The size cap of an answer that is not a Fetch answer: 4 MiB (8c.7).
pub const MAX_CONTROL_ANSWER_BYTES: usize = 4 * 1024 * 1024;

/// The room that a Fetch answer has above `max_batch_bytes` for its headers: 65,536 bytes (8c.7).
pub const FETCH_ANSWER_SLACK: usize = 65_536;

/// Gives the cap of the size of a Fetch answer for a `max_batch_bytes` (8c.7). The request asks for at most
/// `max_batch_bytes`, and a broker can add one batch past the request: Redpanda does so. So the cap is
/// `2 x max_batch_bytes` plus the room for the headers. The decoder still checks each batch against
/// `max_batch_bytes`.
pub fn fetch_answer_cap(max_batch_bytes: usize) -> usize {
    max_batch_bytes.saturating_mul(2).saturating_add(FETCH_ANSWER_SLACK)
}

/// The size cap of a request that Hune sends: 1 MiB. A request holds names and a login message only.
pub const MAX_REQUEST_BYTES: usize = 1 << 20;

/// The most bytes of a varint or a varlong.
pub const VARINT_MAX_BYTES: usize = 10;

/// One request of the closed list of 8c.5, as a key. The order is the order of [`API_KEYS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiKey {
    /// ApiVersions, the first request of a connection.
    ApiVersions,
    /// SaslHandshake.
    SaslHandshake,
    /// SaslAuthenticate.
    SaslAuthenticate,
    /// Metadata.
    Metadata,
    /// ListOffsets.
    ListOffsets,
    /// Fetch.
    Fetch,
    /// FindCoordinator.
    FindCoordinator,
    /// OffsetFetch.
    OffsetFetch,
    /// DescribeGroups.
    DescribeGroups,
}

impl ApiKey {
    /// The nine keys, in the order of [`API_KEYS`].
    pub const ALL: [ApiKey; 9] = [
        ApiKey::ApiVersions,
        ApiKey::SaslHandshake,
        ApiKey::SaslAuthenticate,
        ApiKey::Metadata,
        ApiKey::ListOffsets,
        ApiKey::Fetch,
        ApiKey::FindCoordinator,
        ApiKey::OffsetFetch,
        ApiKey::DescribeGroups,
    ];

    fn index(self) -> usize {
        match self {
            ApiKey::ApiVersions => 0,
            ApiKey::SaslHandshake => 1,
            ApiKey::SaslAuthenticate => 2,
            ApiKey::Metadata => 3,
            ApiKey::ListOffsets => 4,
            ApiKey::Fetch => 5,
            ApiKey::FindCoordinator => 6,
            ApiKey::OffsetFetch => 7,
            ApiKey::DescribeGroups => 8,
        }
    }

    /// Gives the number of the key, as the request header holds it.
    pub fn code(self) -> i16 {
        API_KEYS[self.index()]
    }

    /// Gives the version that Hune sends (8c.5). No version is flexible.
    pub fn version(self) -> i16 {
        match self {
            ApiKey::ApiVersions => 2,
            ApiKey::SaslHandshake => 1,
            ApiKey::SaslAuthenticate => 1,
            ApiKey::Metadata => 8,
            ApiKey::ListOffsets => 5,
            ApiKey::Fetch => 11,
            ApiKey::FindCoordinator => 2,
            ApiKey::OffsetFetch => 5,
            ApiKey::DescribeGroups => 4,
        }
    }

    /// Gives the name of the request, for a fixed message.
    pub fn name(self) -> &'static str {
        match self {
            ApiKey::ApiVersions => "ApiVersions",
            ApiKey::SaslHandshake => "SaslHandshake",
            ApiKey::SaslAuthenticate => "SaslAuthenticate",
            ApiKey::Metadata => "Metadata",
            ApiKey::ListOffsets => "ListOffsets",
            ApiKey::Fetch => "Fetch",
            ApiKey::FindCoordinator => "FindCoordinator",
            ApiKey::OffsetFetch => "OffsetFetch",
            ApiKey::DescribeGroups => "DescribeGroups",
        }
    }

    /// Finds the key of a number, or `None` for a number that is not in [`API_KEYS`].
    pub fn from_code(code: i16) -> Option<ApiKey> {
        ApiKey::ALL.into_iter().find(|k| k.code() == code)
    }
}

/// The fault of a decode. The code maps it to `502 source_bad_response`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// The bytes end before the field ends.
    Truncated,
    /// A length or a count is negative and the field is not nullable, or it is below -1.
    NegativeLength,
    /// A count is larger than the bytes left can hold.
    CountTooLarge,
    /// A string is not valid UTF-8.
    BadUtf8,
    /// A varint has more than 10 bytes, or its value does not fit its type.
    BadVarint,
    /// Bytes are left after the end of the body.
    TrailingBytes,
    /// The size prefix is below 4 or above the cap of the request.
    BadSize,
    /// A field has a value that the layout refuses. The text names the field.
    Invalid(&'static str),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Truncated => f.write_str("the bytes end too early"),
            DecodeError::NegativeLength => f.write_str("a length is negative"),
            DecodeError::CountTooLarge => f.write_str("a count is larger than the bytes left"),
            DecodeError::BadUtf8 => f.write_str("a string is not UTF-8"),
            DecodeError::BadVarint => f.write_str("a varint is not valid"),
            DecodeError::TrailingBytes => f.write_str("bytes are left after the body"),
            DecodeError::BadSize => f.write_str("the size of the answer is not valid"),
            DecodeError::Invalid(what) => write!(f, "invalid field: {what}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// The fault of an encode: a string or a byte block is too long for its length field, or the request
/// is not one of 8c.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    /// A length does not fit its field, or the request is larger than [`MAX_REQUEST_BYTES`].
    TooLong,
    /// The request holds a value that the encoder refuses.
    Invalid(&'static str),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::TooLong => f.write_str("a field is too long"),
            EncodeError::Invalid(what) => write!(f, "invalid request: {what}"),
        }
    }
}

impl std::error::Error for EncodeError {}

/// A reader over a slice. It moves forward only.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    /// Makes a reader at the start of the slice.
    pub fn new(buf: &'a [u8]) -> Reader<'a> {
        Reader { buf, pos: 0 }
    }

    /// Gives the number of bytes that the reader has not read.
    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// Gives the position, in bytes from the start.
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Takes the next `n` bytes.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`] when fewer than `n` bytes are left.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if n > self.remaining() {
            return Err(DecodeError::Truncated);
        }
        let out = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    /// Reads an int8.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`].
    pub fn i8(&mut self) -> Result<i8, DecodeError> {
        Ok(i8::from_be_bytes(self.array()?))
    }

    /// Reads an int16.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`].
    pub fn i16(&mut self) -> Result<i16, DecodeError> {
        Ok(i16::from_be_bytes(self.array()?))
    }

    /// Reads an int32.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`].
    pub fn i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_be_bytes(self.array()?))
    }

    /// Reads an unsigned int32.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`].
    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    /// Reads an int64.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`].
    pub fn i64(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_be_bytes(self.array()?))
    }

    /// Reads a boolean: one byte. A byte that is not 0 is true, as the Kafka clients read it.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`].
    pub fn bool(&mut self) -> Result<bool, DecodeError> {
        Ok(self.i8()? != 0)
    }

    /// Reads the int16 length of a string. `None` is the length -1.
    fn string_len(&mut self) -> Result<Option<usize>, DecodeError> {
        match self.i16()? {
            -1 => Ok(None),
            n if n < 0 => Err(DecodeError::NegativeLength),
            n => Ok(Some(usize::from(n.unsigned_abs()))),
        }
    }

    /// Reads a string that cannot be `null`.
    ///
    /// # Errors
    ///
    /// [`DecodeError::NegativeLength`] for a `null`, [`DecodeError::Truncated`], [`DecodeError::BadUtf8`].
    pub fn string(&mut self) -> Result<String, DecodeError> {
        let n = self.string_len()?.ok_or(DecodeError::NegativeLength)?;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| DecodeError::BadUtf8)
    }

    /// Reads a string that cannot be `null`, as a slice of the buffer. It makes no copy.
    ///
    /// # Errors
    ///
    /// [`DecodeError::NegativeLength`] for a `null`, [`DecodeError::Truncated`], [`DecodeError::BadUtf8`].
    pub fn str_ref(&mut self) -> Result<&'a str, DecodeError> {
        let n = self.string_len()?.ok_or(DecodeError::NegativeLength)?;
        std::str::from_utf8(self.take(n)?).map_err(|_| DecodeError::BadUtf8)
    }

    /// Reads a nullable string.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`], [`DecodeError::NegativeLength`] below -1, [`DecodeError::BadUtf8`].
    pub fn nullable_string(&mut self) -> Result<Option<String>, DecodeError> {
        match self.string_len()? {
            None => Ok(None),
            Some(n) => String::from_utf8(self.take(n)?.to_vec()).map(Some).map_err(|_| DecodeError::BadUtf8),
        }
    }

    /// Reads a byte block that cannot be `null`.
    ///
    /// # Errors
    ///
    /// [`DecodeError::NegativeLength`] or [`DecodeError::Truncated`].
    pub fn bytes(&mut self) -> Result<&'a [u8], DecodeError> {
        let n = self.i32()?;
        let n = usize::try_from(n).map_err(|_| DecodeError::NegativeLength)?;
        self.take(n)
    }

    /// Reads a nullable byte block.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`] or [`DecodeError::NegativeLength`] below -1.
    pub fn nullable_bytes(&mut self) -> Result<Option<&'a [u8]>, DecodeError> {
        match self.i32()? {
            -1 => Ok(None),
            n if n < 0 => Err(DecodeError::NegativeLength),
            n => Ok(Some(self.take(usize::try_from(n).map_err(|_| DecodeError::NegativeLength)?)?)),
        }
    }

    /// Reads the count of an array that cannot be `null`. Each item takes `min_item` bytes at least,
    /// so a count that the bytes left cannot hold is an error before any allocation.
    ///
    /// # Errors
    ///
    /// [`DecodeError::NegativeLength`] or [`DecodeError::CountTooLarge`].
    pub fn array_len(&mut self, min_item: usize) -> Result<usize, DecodeError> {
        let n = self.i32()?;
        let n = usize::try_from(n).map_err(|_| DecodeError::NegativeLength)?;
        if n.checked_mul(min_item.max(1)).is_none_or(|bytes| bytes > self.remaining()) {
            return Err(DecodeError::CountTooLarge);
        }
        Ok(n)
    }

    /// Reads the count of a nullable array. `None` is the count -1.
    ///
    /// # Errors
    ///
    /// [`DecodeError::NegativeLength`] below -1 or [`DecodeError::CountTooLarge`].
    pub fn nullable_array_len(&mut self, min_item: usize) -> Result<Option<usize>, DecodeError> {
        let n = self.i32()?;
        if n == -1 {
            return Ok(None);
        }
        let n = usize::try_from(n).map_err(|_| DecodeError::NegativeLength)?;
        if n.checked_mul(min_item.max(1)).is_none_or(|bytes| bytes > self.remaining()) {
            return Err(DecodeError::CountTooLarge);
        }
        Ok(Some(n))
    }

    /// Reads an unsigned varint of 10 bytes at most.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`], or [`DecodeError::BadVarint`] for more than 10 bytes or a value
    /// above 64 bits.
    pub fn uvarint(&mut self) -> Result<u64, DecodeError> {
        let mut value: u64 = 0;
        for i in 0..VARINT_MAX_BYTES {
            let byte = self.take(1)?[0];
            let part = u64::from(byte & 0x7f);
            if i == VARINT_MAX_BYTES - 1 && part > 1 {
                return Err(DecodeError::BadVarint);
            }
            value |= part << (7 * i);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(DecodeError::BadVarint)
    }

    /// Reads a zig-zag varlong (the record format uses it for the timestamp delta).
    ///
    /// # Errors
    ///
    /// The errors of [`Reader::uvarint`].
    pub fn varlong(&mut self) -> Result<i64, DecodeError> {
        let u = self.uvarint()?;
        Ok(((u >> 1) as i64) ^ -((u & 1) as i64))
    }

    /// Reads a zig-zag varint of 32 bits (the record format uses it for lengths and offset deltas).
    ///
    /// # Errors
    ///
    /// The errors of [`Reader::uvarint`], or [`DecodeError::BadVarint`] for a value outside int32.
    pub fn varint(&mut self) -> Result<i32, DecodeError> {
        i32::try_from(self.varlong()?).map_err(|_| DecodeError::BadVarint)
    }

    /// Checks that the reader has read all bytes.
    ///
    /// # Errors
    ///
    /// [`DecodeError::TrailingBytes`].
    pub fn finish(&self) -> Result<(), DecodeError> {
        if self.remaining() == 0 { Ok(()) } else { Err(DecodeError::TrailingBytes) }
    }
}

/// A writer into a vector. A field that is too long sets a flag, and [`Writer::finish`] gives the error.
#[derive(Debug, Default)]
pub struct Writer {
    buf: Vec<u8>,
    failed: Option<EncodeError>,
}

impl Writer {
    /// Makes an empty writer.
    pub fn new() -> Writer {
        Writer::default()
    }

    /// Writes an int8.
    pub fn i8(&mut self, v: i8) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    /// Writes an int16.
    pub fn i16(&mut self, v: i16) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    /// Writes an int32.
    pub fn i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    /// Writes an int64.
    pub fn i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    /// Writes a boolean.
    pub fn bool(&mut self, v: bool) {
        self.i8(i8::from(v));
    }

    /// Writes a string with an int16 length.
    pub fn string(&mut self, s: &str) {
        match i16::try_from(s.len()) {
            Ok(n) => {
                self.i16(n);
                self.buf.extend_from_slice(s.as_bytes());
            }
            Err(_) => self.failed = Some(EncodeError::TooLong),
        }
    }

    /// Writes a nullable string. `None` is the length -1.
    pub fn nullable_string(&mut self, s: Option<&str>) {
        match s {
            Some(s) => self.string(s),
            None => self.i16(-1),
        }
    }

    /// Writes a byte block with an int32 length.
    pub fn bytes(&mut self, b: &[u8]) {
        match i32::try_from(b.len()) {
            Ok(n) => {
                self.i32(n);
                self.buf.extend_from_slice(b);
            }
            Err(_) => self.failed = Some(EncodeError::TooLong),
        }
    }

    /// Writes the int32 count of an array.
    pub fn array_len(&mut self, n: usize) {
        match i32::try_from(n) {
            Ok(n) => self.i32(n),
            Err(_) => self.failed = Some(EncodeError::TooLong),
        }
    }

    /// Writes bytes with no length.
    pub fn raw(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }

    /// Sets the error of a request that the encoder refuses.
    pub fn refuse(&mut self, what: &'static str) {
        self.failed = Some(EncodeError::Invalid(what));
    }

    /// Gives the bytes, or the first error.
    ///
    /// # Errors
    ///
    /// The error that a field set, or [`EncodeError::TooLong`] for more than [`MAX_REQUEST_BYTES`].
    pub fn finish(self) -> Result<Vec<u8>, EncodeError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        if self.buf.len() > MAX_REQUEST_BYTES {
            return Err(EncodeError::TooLong);
        }
        Ok(self.buf)
    }
}

/// Encodes the unsigned varint of a value. Used by the tests and by nothing else in the client: the
/// client never writes a record.
#[cfg(test)]
pub(crate) fn put_uvarint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Encodes a zig-zag varlong, for the tests.
#[cfg(test)]
pub(crate) fn put_varlong(out: &mut Vec<u8>, v: i64) {
    put_uvarint(out, ((v << 1) ^ (v >> 63)) as u64);
}

/// Makes the frame of a request: the int32 size, the request header version 1 (key, version,
/// correlation id, client id), and the body.
///
/// # Errors
///
/// [`EncodeError::TooLong`] when the client id is too long or the frame is larger than
/// [`MAX_REQUEST_BYTES`].
pub fn encode_request(api: ApiKey, correlation_id: i32, client_id: &str, body: &[u8]) -> Result<Vec<u8>, EncodeError> {
    let mut head = Writer::new();
    head.i16(api.code());
    head.i16(api.version());
    head.i32(correlation_id);
    head.nullable_string(Some(client_id));
    let head = head.finish()?;
    let size = head.len() + body.len();
    if size > MAX_REQUEST_BYTES {
        return Err(EncodeError::TooLong);
    }
    let mut out = Vec::with_capacity(4 + size);
    out.extend_from_slice(&i32::try_from(size).map_err(|_| EncodeError::TooLong)?.to_be_bytes());
    out.extend_from_slice(&head);
    out.extend_from_slice(body);
    Ok(out)
}

/// Checks the size prefix of an answer BEFORE the body is read. A size below 4 (no room for the
/// correlation id) or above `cap` is an error.
///
/// # Errors
///
/// [`DecodeError::BadSize`].
pub fn check_answer_size(size: i32, cap: usize) -> Result<usize, DecodeError> {
    let size = usize::try_from(size).map_err(|_| DecodeError::BadSize)?;
    if size < 4 || size > cap {
        return Err(DecodeError::BadSize);
    }
    Ok(size)
}

/// Splits an answer into the answer header version 0 (the correlation id) and the body.
///
/// # Errors
///
/// [`DecodeError::Truncated`] when the frame has fewer than 4 bytes.
pub fn split_answer_header(frame: &[u8]) -> Result<(i32, &[u8]), DecodeError> {
    let mut r = Reader::new(frame);
    let correlation_id = r.i32()?;
    Ok((correlation_id, &frame[4..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_api_keys_are_the_nine_of_the_spec_in_order() {
        assert_eq!(API_KEYS, [18, 17, 36, 3, 2, 1, 10, 9, 15]);
        let codes: Vec<i16> = ApiKey::ALL.iter().map(|k| k.code()).collect();
        assert_eq!(codes, API_KEYS);
        let versions: Vec<i16> = ApiKey::ALL.iter().map(|k| k.version()).collect();
        assert_eq!(versions, [2, 1, 1, 8, 5, 11, 2, 5, 4]);
        for k in ApiKey::ALL {
            assert_eq!(ApiKey::from_code(k.code()), Some(k));
        }
        assert_eq!(ApiKey::from_code(0), None);
        assert_eq!(ApiKey::from_code(19), None);
    }

    #[test]
    fn integers_are_big_endian_and_a_short_slice_is_truncated() {
        let mut r = Reader::new(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        assert_eq!(r.i8().unwrap(), 1);
        assert_eq!(r.i16().unwrap(), 0x0203);
        assert_eq!(r.i32().unwrap(), 0x0405_0607);
        assert_eq!(r.i64().unwrap(), 0x0809_0a0b_0c0d_0e0f);
        assert_eq!(r.remaining(), 0);
        assert_eq!(r.i8(), Err(DecodeError::Truncated));
        assert_eq!(Reader::new(&[1, 2, 3]).i32(), Err(DecodeError::Truncated));
        assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xfe]).i32().unwrap(), -2);
    }

    #[test]
    fn strings_and_nullable_strings() {
        let mut w = Writer::new();
        w.string("héllo");
        w.nullable_string(None);
        w.nullable_string(Some(""));
        let bytes = w.finish().unwrap();
        let mut r = Reader::new(&bytes);
        assert_eq!(r.string().unwrap(), "héllo");
        assert_eq!(r.nullable_string().unwrap(), None);
        assert_eq!(r.nullable_string().unwrap(), Some(String::new()));
        r.finish().unwrap();
        // A null where the field cannot be null, a length below -1, a length past the end, bad UTF-8.
        assert_eq!(Reader::new(&[0xff, 0xff]).string(), Err(DecodeError::NegativeLength));
        assert_eq!(Reader::new(&[0xff, 0xfe]).nullable_string(), Err(DecodeError::NegativeLength));
        assert_eq!(Reader::new(&[0, 5, b'a']).string(), Err(DecodeError::Truncated));
        assert_eq!(Reader::new(&[0, 1, 0xff]).string(), Err(DecodeError::BadUtf8));
    }

    #[test]
    fn byte_blocks_and_arrays_are_bounded_by_the_bytes_left() {
        let mut w = Writer::new();
        w.bytes(&[9, 8, 7]);
        let b = w.finish().unwrap();
        assert_eq!(Reader::new(&b).bytes().unwrap(), &[9, 8, 7]);
        assert_eq!(Reader::new(&[0xff; 4]).bytes(), Err(DecodeError::NegativeLength));
        assert_eq!(Reader::new(&[0xff; 4]).nullable_bytes().unwrap(), None);
        assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xfe]).nullable_bytes(), Err(DecodeError::NegativeLength));
        assert_eq!(Reader::new(&[0, 0, 0, 9, 1]).bytes(), Err(DecodeError::Truncated));
        // A count of 2 billion with 4 bytes left: an error before any allocation.
        assert_eq!(Reader::new(&[0x7f, 0xff, 0xff, 0xff, 1, 2, 3, 4]).array_len(1), Err(DecodeError::CountTooLarge));
        assert_eq!(Reader::new(&[0, 0, 0, 3, 1, 2, 3]).array_len(1).unwrap(), 3);
        assert_eq!(Reader::new(&[0, 0, 0, 3, 1, 2, 3]).array_len(2), Err(DecodeError::CountTooLarge));
        assert_eq!(Reader::new(&[0xff; 4]).array_len(1), Err(DecodeError::NegativeLength));
        assert_eq!(Reader::new(&[0xff; 4]).nullable_array_len(1).unwrap(), None);
        assert_eq!(Reader::new(&[0, 0, 0, 0]).array_len(4).unwrap(), 0);
        assert_eq!(Reader::new(&[0xff, 0xff, 0xff, 0xfe]).nullable_array_len(1), Err(DecodeError::NegativeLength));
        // An item size of 0 counts as 1, so a count above the bytes left is still an error.
        assert_eq!(Reader::new(&[0, 0, 0, 5, 1]).array_len(0), Err(DecodeError::CountTooLarge));
    }

    #[test]
    fn varints_follow_the_zig_zag_rule() {
        for (bytes, value) in [
            (vec![0x00u8], 0i64),
            (vec![0x01], -1),
            (vec![0x02], 1),
            (vec![0x03], -2),
            (vec![0xac, 0x02], 150),
            (vec![0xab, 0x02], -150),
        ] {
            assert_eq!(Reader::new(&bytes).varlong().unwrap(), value, "{bytes:?}");
        }
        for v in [0i64, 1, -1, 63, -64, 64, 300, -300, i64::from(i32::MAX), i64::from(i32::MIN), i64::MAX, i64::MIN] {
            let mut out = Vec::new();
            put_varlong(&mut out, v);
            assert!(out.len() <= VARINT_MAX_BYTES);
            let mut r = Reader::new(&out);
            assert_eq!(r.varlong().unwrap(), v);
            r.finish().unwrap();
        }
        assert_eq!(Reader::new(&[0xac, 0x02]).varint().unwrap(), 150);
        // A varint of 11 bytes, and a tenth byte above 1, are errors. So is a cut varint.
        assert_eq!(Reader::new(&[0x80; 11]).uvarint(), Err(DecodeError::BadVarint));
        let mut ten = vec![0xff; 9];
        ten.push(0x02);
        assert_eq!(Reader::new(&ten).uvarint(), Err(DecodeError::BadVarint));
        ten[9] = 0x01;
        assert_eq!(Reader::new(&ten).uvarint().unwrap(), u64::MAX);
        assert_eq!(Reader::new(&[0x80]).uvarint(), Err(DecodeError::Truncated));
        // A value outside int32 is refused by `varint`.
        let mut big = Vec::new();
        put_varlong(&mut big, i64::from(i32::MAX) + 1);
        assert_eq!(Reader::new(&big).varint(), Err(DecodeError::BadVarint));
    }

    #[test]
    fn the_request_frame_has_a_size_and_the_header_version_1() {
        let frame = encode_request(ApiKey::Metadata, 7, "hune", &[1, 2, 3]).unwrap();
        // size = 2 + 2 + 4 + (2 + 4) + 3 = 17
        assert_eq!(&frame[..4], &17i32.to_be_bytes());
        assert_eq!(&frame[4..6], &3i16.to_be_bytes());
        assert_eq!(&frame[6..8], &8i16.to_be_bytes());
        assert_eq!(&frame[8..12], &7i32.to_be_bytes());
        assert_eq!(&frame[12..14], &4i16.to_be_bytes());
        assert_eq!(&frame[14..18], b"hune");
        assert_eq!(&frame[18..], &[1, 2, 3]);
        assert_eq!(frame.len(), 4 + 17);
        let too_long = vec![0u8; MAX_REQUEST_BYTES];
        assert_eq!(encode_request(ApiKey::Metadata, 1, "x", &too_long), Err(EncodeError::TooLong));
        let long_id = "x".repeat(40_000);
        assert_eq!(encode_request(ApiKey::Metadata, 1, &long_id, &[]), Err(EncodeError::TooLong));
    }

    #[test]
    fn the_size_prefix_is_checked_before_the_body() {
        assert_eq!(check_answer_size(4, 100), Ok(4));
        assert_eq!(check_answer_size(100, 100), Ok(100));
        assert_eq!(check_answer_size(3, 100), Err(DecodeError::BadSize));
        assert_eq!(check_answer_size(0, 100), Err(DecodeError::BadSize));
        assert_eq!(check_answer_size(-1, 100), Err(DecodeError::BadSize));
        assert_eq!(check_answer_size(101, 100), Err(DecodeError::BadSize));
        assert_eq!(check_answer_size(i32::MAX, MAX_CONTROL_ANSWER_BYTES), Err(DecodeError::BadSize));
    }

    #[test]
    fn the_answer_header_is_the_correlation_id() {
        let (id, body) = split_answer_header(&[0, 0, 0, 9, 1, 2]).unwrap();
        assert_eq!((id, body), (9, &[1u8, 2][..]));
        assert_eq!(split_answer_header(&[0, 0, 1]), Err(DecodeError::Truncated));
    }

    #[test]
    fn the_writer_keeps_the_first_error() {
        let mut w = Writer::new();
        w.string(&"x".repeat(40_000));
        w.i32(1);
        assert_eq!(w.finish(), Err(EncodeError::TooLong));
        let mut w = Writer::new();
        w.refuse("no mechanism");
        assert_eq!(w.finish(), Err(EncodeError::Invalid("no mechanism")));
    }

    #[test]
    fn a_boolean_is_true_for_a_byte_that_is_not_zero() {
        assert!(!Reader::new(&[0]).bool().unwrap());
        assert!(Reader::new(&[1]).bool().unwrap());
        assert!(Reader::new(&[2]).bool().unwrap());
        assert_eq!(Reader::new(&[]).bool(), Err(DecodeError::Truncated));
    }
}
