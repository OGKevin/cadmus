//! Open and read .dict or .dict.dz files.
//!
//! This module contains traits and structs to work with uncompressed .dict and compressed .dict.dz
//! files. These files contain the actual dictionary content. While these readers return the
//! definitions, they do not do any post-processing. Definitions are normally plain text, but they
//! could be HTML, or anything else, in theory (although plain text is the de facto default).
//!
//! To understand some of the constants defined in this module or to understand the internals of
//! the DictReaderDz struct, it is advisable to have a brief look at
//! [the GZip standard](https://tools.ietf.org/html/rfc1952).

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::errors::DictError;
use byteorder::*;

/// Limit size of a word buffer, so that malicious index files cannot request too much memory for a
/// translation.
pub static MAX_BYTES_FOR_BUFFER: u64 = 1_048_576; // No headword definition is larger than 1M.

/// Byte mask to query for existence of FEXTRA field in the flags byte of a `.dz` file.
pub static GZ_FEXTRA: u8 = 0b0000_0100;
/// Byte mask to query for the existence of a file name in a `.dz` file.
pub static GZ_FNAME: u8 = 0b0000_1000; // Indicates whether a file name is contained in the archive.
/// Byte mask to query for the existence of a comment in a `.dz` file.
pub static GZ_COMMENT: u8 = 0b0001_0000; // Indicates, whether a comment is present.
/// Byte mask to detect that a comment is contained in a `.dz` file.
pub static GZ_FHCRC: u8 = 0b0000_0010;

/// A dictionary (content) reader.
///
/// This type abstracts from the underlying seek operations required for lookup
/// of headwords and provides easy methods to search for a word given a certain
/// offset and length. Users of a type which implements this trait don't need to care about compression
/// of the dictionary.
pub trait DictReader: Send {
    /// Fetch the definition from the dictionary at offset and length.
    fn fetch_definition(&mut self, start_offset: u64, length: u64) -> Result<String, DictError>;

    /// Size of the uncompressed dictionary in bytes.
    fn content_length(&self) -> u64;
}

/// Raw Dict reader.
///
/// This reader can read uncompressed .dict files.
pub struct DictReaderRaw<B: Read + Seek> {
    dict_data: B,
    total_length: u64,
}

impl<B: Read + Seek> DictReaderRaw<B> {
    /// Get a new DictReader from a Reader.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub fn new(mut dict_data: B) -> Result<DictReaderRaw<B>, DictError> {
        let end = dict_data.seek(SeekFrom::End(0))?;
        Ok(DictReaderRaw {
            dict_data,
            total_length: end,
        })
    }
}

impl<B: Read + Seek + Send> DictReader for DictReaderRaw<B> {
    /// Fetch definition from dictionary.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(start_offset, length))
    )]
    fn fetch_definition(&mut self, start_offset: u64, length: u64) -> Result<String, DictError> {
        if length > MAX_BYTES_FOR_BUFFER {
            return Err(DictError::MemoryError);
        }

        if start_offset.saturating_add(length) > self.total_length {
            return Err(DictError::IoError(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "a \
                      seek beyond the end of uncompressed data was requested",
            )));
        }

        self.dict_data.seek(SeekFrom::Start(start_offset))?;
        let mut read_data = vec![0; length as usize];
        let bytes_read = self.dict_data.read(read_data.as_mut_slice())? as u64;
        if bytes_read != length {
            // reading from end of file?
            return Err(DictError::IoError(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "seek beyond end of file",
            )));
        }
        Ok(String::from_utf8(read_data)?)
    }

    fn content_length(&self) -> u64 {
        self.total_length
    }
}

/// Load a `DictReader` from file.
///
/// This function loads a `Dictreader` from a file and transparently selects
/// the correct reader using the file type extension, so the callee doesn't need to care about
/// compression (`.dz`).
///
/// # Errors
///
/// The function can return a `DictError`, which can either occur if a I/O error occurs, or when
/// the GZ compressed file is invalid.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub fn load_dict<P: AsRef<Path>>(path: P) -> Result<Box<dyn DictReader>, DictError> {
    if path.as_ref().extension() == Some(OsStr::new("dz")) {
        let reader = File::open(path)?;
        Ok(Box::new(DictReaderDz::new(reader)?))
    } else {
        let reader = BufReader::new(File::open(path)?);
        Ok(Box::new(DictReaderRaw::new(reader)?))
    }
}

/// Gzip Dict reader
///
/// This reader can read compressed .dict files with the file name suffix .dz.
/// This format is documented in RFC 1952 and in `man dictzip`. An example implementation can be
/// found in the dict daemon (dictd) in `data.c`.
pub struct DictReaderDz<B: Read + Seek> {
    /// Compressed DZ dictionary.
    dzdict: B,
    /// Length of an uncompressed chunk.
    uchunk_length: usize,
    /// End of compressed data.
    end_compressed_data: usize,
    /// Offsets in file where a new compressed chunk starts.
    chunk_offsets: Vec<usize>,
    /// Total size of uncompressed file.
    ufile_length: u64, // Has u64 to be quicker in comparing to offsets.
}

#[derive(Debug)]
// A (GZ) chunk, representing length and offset withing the compressed file.
struct Chunk {
    offset: usize,
    length: usize,
    uchunk_length: usize,
}

/// Longest file name or comment accepted in the header of a `.dz` file.
const MAX_TEXT_FIELD: u64 = 64 * 1024;

/// Skips the zero-terminated file name or comment in the header of a `.dz`
/// file.
fn skip_text_field<B: BufRead>(reader: &mut B) -> Result<(), DictError> {
    let mut field = Vec::new();
    reader.take(MAX_TEXT_FIELD).read_until(b'\0', &mut field)?;
    if field.last() != Some(&b'\0') {
        return Err(DictError::InvalidFileFormat(
            "text field in the gzip header has no end".into(),
            None,
        ));
    }
    Ok(())
}

/// Reads the size of the uncompressed dictionary: the last four bytes of a
/// `.dz` file.
///
/// They follow the chunks, an empty final block and a checksum. The size is
/// refused when the chunks, which hold at most `capacity` bytes and end at
/// `end_of_chunks`, cannot contain it.
fn uncompressed_length<B: Read + Seek>(
    reader: &mut B,
    end_of_chunks: u64,
    capacity: u64,
) -> Result<u64, DictError> {
    let position = reader.seek(SeekFrom::End(-4))?;
    let length = u64::from(reader.read_u32::<LittleEndian>()?);
    if position < end_of_chunks || length > capacity {
        return Err(DictError::InvalidFileFormat(
            "dictzip chunks do not match the length of the file".into(),
            None,
        ));
    }
    Ok(length)
}

impl<B: Read + Seek> DictReaderDz<B> {
    /// Get a new DictReader from a Reader.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub fn new(dzdict: B) -> Result<DictReaderDz<B>, DictError> {
        let mut buffered_dzdict = BufReader::new(dzdict);
        let mut header = vec![0u8; 12];
        buffered_dzdict.read_exact(&mut header)?;
        if header[0..2] != [0x1F, 0x8B] {
            return Err(DictError::InvalidFileFormat(
                "Not in gzip format".into(),
                None,
            ));
        }

        let flags = &header[3]; // Bitmap of gzip attributes.
        if (flags & GZ_FEXTRA) == 0 {
            // Check whether FLG.FEXTRA is set.
            return Err(DictError::InvalidFileFormat(
                "Extra flag (FLG.FEXTRA) \
                       not set, not in gzip + dzip format"
                    .into(),
                None,
            ));
        }

        // Read XLEN, length of extra FEXTRA field.
        let xlen = LittleEndian::read_u16(&header[10..12]);

        // Read FEXTRA data.
        let mut fextra = vec![0u8; xlen as usize];
        buffered_dzdict.read_exact(&mut fextra)?;

        if fextra.len() < 10 || fextra[0..2] != *b"RA" {
            return Err(DictError::InvalidFileFormat(
                "No dictzip info found in FEXTRA \
                    header (behind XLEN, in SI1SI2 fields)"
                    .into(),
                None,
            ));
        }

        let length_subfield = LittleEndian::read_u16(&fextra[2..4]);
        if length_subfield != xlen - 4 {
            return Err(DictError::InvalidFileFormat(
                "dictzip subfield does not fill the FEXTRA header".into(),
                None,
            ));
        }
        let subf_version = LittleEndian::read_u16(&fextra[4..6]);
        if subf_version != 1 {
            return Err(DictError::InvalidFileFormat(
                "Unimplemented dictzip \
                     version, only ver 1 supported"
                    .into(),
                None,
            ));
        }

        // Before compression, the file is split into evenly-sized chunks and the size information
        // is put right after the version information:
        let uchunk_length = LittleEndian::read_u16(&fextra[6..8]);
        // Number of chunks in the file.
        let chunk_count = LittleEndian::read_u16(&fextra[8..10]);
        if chunk_count == 0 || uchunk_length == 0 {
            return Err(DictError::InvalidFileFormat(
                "No compressed chunks in \
                    file or broken header information"
                    .into(),
                None,
            ));
        }

        // Compute number of possible chunks which would fit into the FEXTRA field; used for
        // validity check. The first 10 bytes of FEXTRA are header information, the rest are 2-byte,
        // little-endian numbers.
        let numbers_chunks_which_would_fit = ((fextra.len() - 10) / 2) as u16; // each chunk represented by u16 == 2 bytes
        // Check that number of claimed chunks fits within given size for subfield.
        if numbers_chunks_which_would_fit != chunk_count {
            return Err(DictError::InvalidFileFormat(
                format!(
                    "Expected {} chunks \
                      according to dictzip header, but the FEXTRA field can \
                      accomodate {}; possibly broken file",
                    chunk_count, numbers_chunks_which_would_fit
                ),
                None,
            ));
        }

        if (flags & GZ_FNAME) != 0 {
            skip_text_field(&mut buffered_dzdict)?;
        }

        if (flags & GZ_COMMENT) != 0 {
            skip_text_field(&mut buffered_dzdict)?;
        }

        // Skip CRC stuff, 2 bytes.
        if (flags & GZ_FHCRC) != 0 {
            buffered_dzdict.seek(SeekFrom::Current(2))?;
        }

        // Save length of each compressed chunk.
        let mut chunk_offsets = Vec::with_capacity(chunk_count as usize);
        // Save position of last compressed byte (this is NOT EOF, could be followed by CRC checksum).
        let mut end_compressed_data = buffered_dzdict.seek(SeekFrom::Current(0))? as usize;
        // After the various header bytes parsed above, the list of chunk lengths can be found (slice for easier indexing).
        let chunks_from_header = &fextra[10usize..(10 + chunk_count * 2) as usize];

        // Iterate over each 2nd byte, parse u16.
        for index in (0..chunks_from_header.len()).filter(|i| (i % 2) == 0) {
            let index = index as usize;
            let compressed_len =
                LittleEndian::read_u16(&chunks_from_header[index..(index + 2)]) as usize;
            chunk_offsets.push(end_compressed_data);
            end_compressed_data += compressed_len;
        }

        let ufile_length = uncompressed_length(
            &mut buffered_dzdict,
            end_compressed_data as u64,
            u64::from(chunk_count) * u64::from(uchunk_length),
        )?;

        Ok(DictReaderDz {
            dzdict: buffered_dzdict.into_inner(),
            chunk_offsets,
            end_compressed_data,
            uchunk_length: uchunk_length as usize,
            ufile_length,
        })
    }

    /// The compressed chunks that hold `length` bytes from `start_offset`.
    /// `length` must not be zero.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(start_offset, length))
    )]
    fn get_chunks_for(&self, start_offset: u64, length: u64) -> Vec<Chunk> {
        let mut chunks = Vec::new();
        let start_chunk = start_offset as usize / self.uchunk_length;
        let end_chunk = (start_offset + length - 1) as usize / self.uchunk_length;
        for id in start_chunk..=end_chunk {
            let chunk_length = match self.chunk_offsets.get(id + 1) {
                Some(next) => next - self.chunk_offsets[id],
                None => self.end_compressed_data - self.chunk_offsets[id],
            };
            let start = (id as u64).saturating_mul(self.uchunk_length as u64);
            let remaining = self.ufile_length.saturating_sub(start);
            chunks.push(Chunk {
                offset: self.chunk_offsets[id],
                length: chunk_length,
                uchunk_length: (self.uchunk_length as u64).min(remaining) as usize,
            });
        }

        chunks
    }

    // Inflate a dictdz chunk.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(data_len = data.len())))]
    fn inflate(&self, data: Vec<u8>, uchunk_length: usize) -> Result<Vec<u8>, DictError> {
        let mut decoder = flate2::Decompress::new(false);
        let mut decoded = vec![0u8; uchunk_length];
        decoder.decompress(
            data.as_slice(),
            decoded.as_mut_slice(),
            flate2::FlushDecompress::None,
        )?;
        if decoder.total_out() != uchunk_length as u64 {
            return Err(DictError::InvalidFileFormat(
                "dictzip chunk has an unexpected length".into(),
                None,
            ));
        }
        Ok(decoded)
    }
}

impl<B: Read + Seek + Send> DictReader for DictReaderDz<B> {
    // Fetch definition from the dictionary.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(start_offset, length))
    )]
    fn fetch_definition(&mut self, start_offset: u64, length: u64) -> Result<String, DictError> {
        if length > MAX_BYTES_FOR_BUFFER {
            return Err(DictError::MemoryError);
        }
        if start_offset.saturating_add(length) > self.ufile_length {
            return Err(DictError::IoError(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "a \
                      seek beyond the end of uncompressed data was requested",
            )));
        }
        if length == 0 {
            return Ok(String::new());
        }
        let cut_front = start_offset as usize % self.uchunk_length;
        let mut data = Vec::new();
        for chunk in self.get_chunks_for(start_offset, length) {
            self.dzdict.seek(SeekFrom::Start(chunk.offset as u64))?;
            let mut compressed = vec![0u8; chunk.length];
            self.dzdict.read_exact(&mut compressed)?;
            data.extend_from_slice(&self.inflate(compressed, chunk.uchunk_length)?);
        }
        data.truncate(cut_front + length as usize);
        data.drain(..cut_front);
        Ok(String::from_utf8(data)?)
    }

    fn content_length(&self) -> u64 {
        self.ufile_length
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::test_support::dictzip;
    use std::io::Cursor;

    const CONTENT: &[u8] = b"first entry, second entry, last one!";

    fn open(file: Vec<u8>) -> Result<DictReaderDz<Cursor<Vec<u8>>>, DictError> {
        DictReaderDz::new(Cursor::new(file))
    }

    #[test]
    fn reads_the_size_and_entries_of_a_compressed_dictionary() {
        for chunk_length in [5, 12, 18, 36, 4096] {
            let mut reader = open(dictzip(CONTENT, chunk_length)).expect("open");
            assert_eq!(reader.content_length(), CONTENT.len() as u64);
            for (start, end) in [(0, 11), (13, 25), (27, 36), (0, 36), (36, 36)] {
                let text = reader
                    .fetch_definition(start as u64, (end - start) as u64)
                    .expect("entry");
                assert_eq!(text.as_bytes(), &CONTENT[start..end], "{chunk_length}");
            }
        }
    }

    #[test]
    fn refuses_entries_outside_the_dictionary() {
        let mut reader = open(dictzip(CONTENT, 12)).expect("open");
        assert!(reader.fetch_definition(30, 7).is_err());
        assert!(reader.fetch_definition(u64::MAX, 2).is_err());
        assert!(reader.fetch_definition(0, u64::MAX).is_err());
    }

    #[test]
    fn damaged_files_are_errors() {
        let good = dictzip(CONTENT, 12);
        for length in 0..good.len() {
            let _ =
                open(good[..length].to_vec()).and_then(|mut reader| reader.fetch_definition(0, 11));
        }
        for position in 0..good.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut damaged = good.clone();
                damaged[position] = value;
                if let Ok(mut reader) = open(damaged) {
                    for (start, length) in [(0, 11), (0, 36), (24, 12)] {
                        let _ = reader.fetch_definition(start, length);
                    }
                }
            }
        }
    }

    #[test]
    fn refuses_a_size_the_chunks_cannot_hold() {
        let mut file = dictzip(CONTENT, 12);
        let end = file.len();
        file[end - 4..].copy_from_slice(&37u32.to_le_bytes());
        assert!(open(file).is_err());
    }

    #[test]
    fn reads_a_short_last_chunk_and_across_a_chunk_boundary() {
        let mut reader = open(dictzip(CONTENT, 10)).expect("open");
        for (start, end) in [(8, 18), (24, 36), (30, 36), (28, 33)] {
            let text = reader
                .fetch_definition(start as u64, (end - start) as u64)
                .expect("entry");
            assert_eq!(text.as_bytes(), &CONTENT[start..end]);
        }
    }

    #[test]
    fn refuses_a_chunk_with_no_compressed_bytes() {
        let mut file = dictzip(CONTENT, 12);
        let last_chunk_length = 22 + 2 * 2;
        file[last_chunk_length..last_chunk_length + 2].copy_from_slice(&0u16.to_le_bytes());
        let mut reader = open(file).expect("open");
        assert!(reader.fetch_definition(24, 12).is_err());
    }

    #[test]
    fn refuses_a_text_field_without_end() {
        let mut file = dictzip(CONTENT, 12);
        file[3] = GZ_FEXTRA | GZ_COMMENT;
        let header = 12 + usize::from(u16::from_le_bytes([file[10], file[11]]));
        file.truncate(header);
        file.extend(std::iter::repeat_n(b'x', 200_000));
        assert!(open(file).is_err());
    }
}
