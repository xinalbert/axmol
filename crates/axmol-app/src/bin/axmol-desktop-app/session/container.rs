use std::{
    collections::HashSet,
    fmt,
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::Path,
};

use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use serde::{
    Deserializer, Serialize,
    de::{MapAccess, SeqAccess, Visitor},
};

use crate::jobs::Cancellation;

use super::Version;

const PREFIX: &[u8; 12] = b"AXMOL\0\r\n\x01\0\x01\0";
pub(super) const LIMIT: u64 = 128 * 1024 * 1024;
const LINKED_LIMIT: u64 = 512 * 1024 * 1024;

#[cfg(test)]
pub(super) fn read(path: &Path, cancel: &Cancellation) -> Result<Vec<u8>, String> {
    read_validated(path, cancel, None)
}

pub(super) fn read_versioned(
    path: &Path,
    cancel: &Cancellation,
) -> Result<(Vec<u8>, Version), String> {
    let mut fields = VersionFields::default();
    let bytes = read_validated(path, cancel, Some(&mut fields))?;
    let version = Version {
        schema_major: fields.major.ok_or("missing field `schema_major`")?,
        schema_minor: fields.minor.ok_or("missing field `schema_minor`")?,
        required_features: fields.features.ok_or("missing field `required_features`")?,
    };
    Ok((bytes, version))
}

fn read_validated(
    path: &Path,
    cancel: &Cancellation,
    version: Option<&mut VersionFields>,
) -> Result<Vec<u8>, String> {
    let bytes = read_payload(path, cancel)?;
    let mut json = serde_json::Deserializer::from_slice(&bytes);
    json.deserialize_any(UniqueFields { cancel, version })
        .map_err(message)?;
    json.end().map_err(message)?;
    Ok(bytes)
}

fn read_payload(path: &Path, cancel: &Cancellation) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(message)?;
    if file.metadata().map_err(message)?.len() > LINKED_LIMIT + 1024 * 1024 {
        return Err("compressed session exceeds the file size limit".into());
    }
    let mut reader = BufReader::new(file);
    let mut prefix = [0; 12];
    reader.read_exact(&mut prefix).map_err(message)?;
    if prefix[..8] != PREFIX[..8] {
        return Err("invalid AXMol session signature".into());
    }
    if prefix[8..] != PREFIX[8..] {
        let version = u16::from_le_bytes([prefix[8], prefix[9]]);
        return Err(format!(
            "unsupported session container {version}, compression {}, flags {}",
            prefix[10], prefix[11]
        ));
    }
    let mut length = [0; 8];
    reader.read_exact(&mut length).map_err(message)?;
    let length = u64::from_le_bytes(length);
    if !(1..=LINKED_LIMIT).contains(&length) {
        return Err(format!(
            "declared session payload must be between 1 and {LINKED_LIMIT} bytes"
        ));
    }
    let mut decoder = GzDecoder::new(reader);
    let mut bytes = Vec::new();
    let mut payload = decoder.by_ref().take(length + 1);
    let mut chunk = vec![0; 64 * 1024];
    loop {
        cancel.check()?;
        let count = payload.read(&mut chunk).map_err(message)?;
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
    if bytes.len() as u64 != length {
        return Err(format!(
            "session payload length differs from declared {length} bytes"
        ));
    }
    if !decoder.into_inner().fill_buf().map_err(message)?.is_empty() {
        return Err("unexpected bytes after session gzip member".into());
    }
    Ok(bytes)
}

pub(super) fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    write_with_limit(path, value, LIMIT)
}

/// Linked trajectories retain only topology/view metadata and one seed frame.
pub(super) fn write_session(
    path: &Path,
    value: &impl Serialize,
    linked: bool,
) -> Result<(), String> {
    if linked {
        write_with_limit(path, value, LINKED_LIMIT)
    } else {
        write(path, value)
    }
}

fn write_with_limit(path: &Path, value: &impl Serialize, limit: u64) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(message)?;
    write_payload(temp.as_file_mut(), value, limit)?;
    temp.persist(path).map_err(message)?;
    Ok(())
}

fn write_payload(mut file: &mut File, value: &impl Serialize, limit: u64) -> Result<(), String> {
    file.write_all(PREFIX).map_err(message)?;
    file.write_all(&[0; 8]).map_err(message)?;
    let mut payload = Bounded {
        writer: GzEncoder::new(&mut file, Compression::default()),
        size: 0,
        limit,
    };
    // Buffer the JSON writer's small field writes before compression.
    {
        let mut buffer = std::io::BufWriter::new(&mut payload);
        serde_json::to_writer(&mut buffer, value).map_err(message)?;
        buffer.flush().map_err(message)?;
    }
    let Bounded {
        writer,
        size: length,
        ..
    } = payload;
    let file = writer.finish().map_err(message)?;
    file.seek(SeekFrom::Start(PREFIX.len() as u64))
        .map_err(message)?;
    file.write_all(&length.to_le_bytes()).map_err(message)?;
    file.sync_all().map_err(message)?;
    Ok(())
}

fn message(error: impl fmt::Display) -> String {
    error.to_string()
}

struct Bounded<W> {
    writer: W,
    size: u64,
    limit: u64,
}

impl<W: Write> Write for Bounded<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.len() as u64 > self.limit - self.size {
            return Err(std::io::Error::other(format!(
                "session payload exceeds {} bytes",
                self.limit
            )));
        }
        let written = self.writer.write(buf)?;
        self.size += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.writer.flush()
    }
}

#[derive(Default)]
struct VersionFields {
    major: Option<u16>,
    minor: Option<u16>,
    features: Option<Vec<String>>,
}

struct UniqueFields<'a> {
    cancel: &'a Cancellation,
    version: Option<&'a mut VersionFields>,
}

impl<'de> serde::de::DeserializeSeed<'de> for UniqueFields<'_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for UniqueFields<'_> {
    type Value = ();

    fn expecting(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.write_str("JSON without duplicate object fields")
    }

    fn visit_map<M: MapAccess<'de>>(mut self, mut map: M) -> Result<(), M::Error> {
        let mut keys = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            self.cancel.check().map_err(serde::de::Error::custom)?;
            if !keys.insert(key.clone()) {
                return Err(serde::de::Error::custom(format!(
                    "duplicate JSON field {key:?}"
                )));
            }
            if let Some(version) = self.version.as_deref_mut() {
                match key.as_str() {
                    "schema_major" => {
                        version.major = Some(map.next_value()?);
                        continue;
                    }
                    "schema_minor" => {
                        version.minor = Some(map.next_value()?);
                        continue;
                    }
                    "required_features" => {
                        version.features = Some(map.next_value()?);
                        continue;
                    }
                    _ => {}
                }
            }
            map.next_value_seed(Self {
                cancel: self.cancel,
                version: None,
            })?;
        }
        Ok(())
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<(), S::Error> {
        while seq
            .next_element_seed(Self {
                cancel: self.cancel,
                version: None,
            })?
            .is_some()
        {
            self.cancel.check().map_err(serde::de::Error::custom)?;
        }
        Ok(())
    }

    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde::{Serializer, ser::SerializeSeq};

    use super::*;

    #[test]
    fn version_is_read_from_root_fields_in_any_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("version.axmol");
        write(
            &path,
            &serde_json::json!({
                "records": [{"schema_major": 9}],
                "required_features": ["object_tree"],
                "schema_minor": 4,
                "schema_major": 1
            }),
        )
        .unwrap();
        let (_, version) = read_versioned(&path, &Cancellation::default()).unwrap();
        assert_eq!(version.schema_major, 1);
        assert_eq!(version.schema_minor, 4);
        assert_eq!(version.required_features, ["object_tree"]);
    }

    #[test]
    fn malformed_containers_and_duplicate_fields_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("case.axmol");
        let value = serde_json::json!({"a": 1});
        let cancel = Cancellation::default();
        write(&path, &value).unwrap();
        let good = fs::read(&path).unwrap();
        assert_eq!(read(&path, &cancel).unwrap(), b"{\"a\":1}");

        let mut checksum = good.clone();
        let checksum_byte = checksum.len() - 8;
        checksum[checksum_byte] ^= 1;
        let mut length = good.clone();
        length[12] += 1;
        let mut oversized = good.clone();
        oversized[12..20].copy_from_slice(&(LINKED_LIMIT + 1).to_le_bytes());
        let mut trailing = good.clone();
        trailing.push(0);
        let mut repeated_member = good.clone();
        repeated_member.extend_from_slice(&good[20..]);
        for broken in [
            checksum,
            length,
            oversized,
            trailing,
            repeated_member,
            good[..good.len() - 1].to_vec(),
        ] {
            fs::write(&path, broken).unwrap();
            assert!(read(&path, &cancel).is_err());
        }

        let json = br#"{"unknown":[{"field":5,"field":6}]}"#;
        let mut file = File::create(&path).unwrap();
        file.write_all(PREFIX).unwrap();
        file.write_all(&(json.len() as u64).to_le_bytes()).unwrap();
        let mut gzip = GzEncoder::new(file, Compression::default());
        gzip.write_all(json).unwrap();
        gzip.finish().unwrap();
        assert!(
            read(&path, &cancel)
                .unwrap_err()
                .contains("duplicate JSON field")
        );
    }

    #[test]
    fn failed_write_preserves_existing_file() {
        struct Interrupted;

        impl Serialize for Interrupted {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let mut seq = serializer.serialize_seq(None)?;
                seq.serialize_element(&"data".repeat(4096))?;
                Err(serde::ser::Error::custom(
                    "simulated late serialization failure",
                ))
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("existing.axmol");
        write(&path, &"original").unwrap();
        let original = fs::read(&path).unwrap();
        assert!(
            write(&path, &Interrupted)
                .unwrap_err()
                .contains("simulated late")
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
