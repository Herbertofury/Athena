//! Lossless JSON paths. UTF-8 paths keep their existing string representation;
//! other native paths use an explicitly platform-tagged hexadecimal encoding.
//! Encoded paths cannot be decoded on a different platform.

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, MapAccess, Visitor},
};
use std::{
    fmt,
    path::{Path, PathBuf},
};

/// Borrow a native path for serialization, including inside `serde_json::json!`.
pub struct PathRef<'a>(pub &'a Path);

impl Serialize for PathRef<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize(self.0, serializer)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "platform", rename_all = "lowercase", deny_unknown_fields)]
enum EncodedPath {
    Unix { bytes_hex: String },
    Windows { utf16le_hex: String },
}

/// Serde field helper for a `PathBuf`; ordinary UTF-8 paths remain JSON strings.
pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    if let Some(text) = path.to_str() {
        return serializer.serialize_str(text);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        EncodedPath::Unix {
            bytes_hex: hex::encode(path.as_os_str().as_bytes()),
        }
        .serialize(serializer)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let bytes: Vec<u8> = path
            .as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect();
        EncodedPath::Windows {
            utf16le_hex: hex::encode(bytes),
        }
        .serialize(serializer)
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(serde::ser::Error::custom(
            "native path encoding is unsupported on this platform",
        ))
    }
}

/// Decode a string or a strict native-path object for the current platform.
pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
    struct PathVisitor;
    impl<'de> Visitor<'de> for PathVisitor {
        type Value = PathBuf;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a path string or a platform-tagged native path")
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<PathBuf, E> {
            Ok(PathBuf::from(value))
        }

        fn visit_string<E: de::Error>(self, value: String) -> Result<PathBuf, E> {
            Ok(PathBuf::from(value))
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<PathBuf, M::Error> {
            let encoded = EncodedPath::deserialize(de::value::MapAccessDeserializer::new(map))?;
            match encoded {
                EncodedPath::Unix { bytes_hex } => {
                    #[cfg(unix)]
                    {
                        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
                        let bytes = hex::decode(bytes_hex).map_err(|error| {
                            de::Error::custom(format!("invalid Unix native-path hex: {error}"))
                        })?;
                        Ok(PathBuf::from(OsString::from_vec(bytes)))
                    }
                    #[cfg(not(unix))]
                    {
                        let _ = bytes_hex;
                        Err(de::Error::custom(
                            "Unix native-path bytes are incompatible with this platform",
                        ))
                    }
                }
                EncodedPath::Windows { utf16le_hex } => {
                    #[cfg(windows)]
                    {
                        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
                        let bytes = hex::decode(utf16le_hex).map_err(|error| {
                            de::Error::custom(format!("invalid Windows native-path hex: {error}"))
                        })?;
                        let (encoded_units, remainder) = bytes.as_chunks::<2>();
                        if !remainder.is_empty() {
                            return Err(de::Error::custom(
                                "Windows native-path hex must contain complete UTF-16LE code units",
                            ));
                        }
                        let units: Vec<u16> = encoded_units
                            .iter()
                            .map(|pair| u16::from_le_bytes(*pair))
                            .collect();
                        Ok(PathBuf::from(OsString::from_wide(&units)))
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = utf16le_hex;
                        Err(de::Error::custom(
                            "Windows native-path UTF-16LE is incompatible with this platform",
                        ))
                    }
                }
            }
        }
    }
    deserializer.deserialize_any(PathVisitor)
}

struct DecodedPath(PathBuf);

impl<'de> Deserialize<'de> for DecodedPath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize(deserializer).map(Self)
    }
}

/// Serde helpers for `Option<PathBuf>`. Use `#[serde(default)]` as well when a
/// missing field should keep its previous `None` default.
pub mod option {
    use super::*;

    pub fn serialize<S: Serializer>(
        path: &Option<PathBuf>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match path {
            Some(path) => serializer.serialize_some(&PathRef(path)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<PathBuf>, D::Error> {
        Ok(Option::<DecodedPath>::deserialize(deserializer)?.map(|path| path.0))
    }
}

/// Serde helpers for `Vec<PathBuf>` without changing the surrounding JSON array.
pub mod vec {
    use super::*;

    pub fn serialize<S: Serializer>(paths: &[PathBuf], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(paths.iter().map(|path| PathRef(path)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<PathBuf>, D::Error> {
        Ok(Vec::<DecodedPath>::deserialize(deserializer)?
            .into_iter()
            .map(|path| path.0)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Paths {
        #[serde(with = "super")]
        path: PathBuf,
        #[serde(default, with = "super::option")]
        optional: Option<PathBuf>,
        #[serde(default, with = "super::vec")]
        many: Vec<PathBuf>,
    }

    #[test]
    fn utf8_path_json_is_unchanged_including_optional_and_vector_fields() {
        let paths = Paths {
            path: PathBuf::from("relative/🦀"),
            optional: Some(PathBuf::from("with spaces")),
            many: ["", "literal\\path"]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
        };
        let encoded = serde_json::to_string(&paths).unwrap();
        assert_eq!(
            encoded,
            r#"{"path":"relative/🦀","optional":"with spaces","many":["","literal\\path"]}"#
        );
        assert_eq!(serde_json::from_str::<Paths>(&encoded).unwrap(), paths);
        assert_eq!(
            serde_json::to_string(&PathRef(&paths.path)).unwrap(),
            serde_json::to_string(&paths.path).unwrap()
        );

        let omitted: Paths = serde_json::from_value(json!({"path":"x"})).unwrap();
        assert_eq!(omitted.optional, None);
        assert!(omitted.many.is_empty());
        assert_eq!(
            serde_json::to_string(&omitted).unwrap(),
            r#"{"path":"x","optional":null,"many":[]}"#
        );
    }

    #[cfg(unix)]
    fn distinct_native_names() -> [PathBuf; 2] {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        [0xff, 0xfe].map(|byte| PathBuf::from(OsString::from_vec(vec![b'x', b'/', byte])))
    }

    #[cfg(windows)]
    fn distinct_native_names() -> [PathBuf; 2] {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        [0xd800, 0xd801].map(|unit| PathBuf::from(OsString::from_wide(&[0x78, 0x5c, unit])))
    }

    #[test]
    #[cfg(any(unix, windows))]
    fn native_names_that_lossy_display_collapses_remain_distinct_and_round_trip() {
        let [first, second] = distinct_native_names();
        assert_eq!(first.to_string_lossy(), second.to_string_lossy());
        assert_ne!(first, second);
        let first_json = serde_json::to_string(&PathRef(&first)).unwrap();
        let second_json = serde_json::to_string(&PathRef(&second)).unwrap();
        assert_ne!(first_json, second_json);
        #[cfg(unix)]
        assert_eq!(first_json, r#"{"platform":"unix","bytes_hex":"782fff"}"#);
        #[cfg(windows)]
        assert_eq!(
            first_json,
            r#"{"platform":"windows","utf16le_hex":"78005c0000d8"}"#
        );
        assert!(
            serde_json::from_str::<PathBuf>(&first_json).is_err(),
            "legacy readers must not silently reinterpret encoded paths"
        );

        let paths = Paths {
            path: first.clone(),
            optional: Some(second.clone()),
            many: vec![first, PathBuf::from("ordinary"), second],
        };
        let encoded = serde_json::to_vec(&paths).unwrap();
        assert_eq!(serde_json::from_slice::<Paths>(&encoded).unwrap(), paths);
    }

    #[test]
    #[cfg(any(unix, windows))]
    fn malformed_native_encodings_are_rejected_strictly() {
        let (platform, field, valid_hex) = if cfg!(windows) {
            ("windows", "utf16le_hex", "00d8")
        } else {
            ("unix", "bytes_hex", "ff")
        };
        let decode = |encoded: &str| {
            let mut deserializer = serde_json::Deserializer::from_str(encoded);
            super::deserialize(&mut deserializer)
        };
        for malformed in [
            "null".to_owned(),
            "[]".to_owned(),
            "42".to_owned(),
            "true".to_owned(),
            "{}".to_owned(),
            format!(r#"{{"platform":"unknown","{field}":"{valid_hex}"}}"#),
            format!(r#"{{"platform":"{platform}","{field}":"z0"}}"#),
            format!(r#"{{"platform":"{platform}","{field}":"f"}}"#),
            format!(r#"{{"platform":"{platform}","{field}":0}}"#),
            format!(r#"{{"platform":"{platform}","{field}":"{valid_hex}","extra":true}}"#),
            format!(
                r#"{{"platform":"{platform}","{field}":"{valid_hex}","{field}":"{valid_hex}"}}"#
            ),
            format!(
                r#"{{"platform":"{platform}","platform":"{platform}","{field}":"{valid_hex}"}}"#
            ),
        ] {
            assert!(
                decode(&malformed).is_err(),
                "accepted malformed native path: {malformed}"
            );
        }
        #[cfg(windows)]
        assert!(
            decode(r#"{"platform":"windows","utf16le_hex":"00"}"#)
                .unwrap_err()
                .to_string()
                .contains("complete UTF-16LE code units")
        );
        let incompatible = if cfg!(windows) {
            r#"{"platform":"unix","bytes_hex":"ff"}"#
        } else {
            r#"{"platform":"windows","utf16le_hex":"00d8"}"#
        };
        assert!(
            decode(incompatible)
                .unwrap_err()
                .to_string()
                .contains("incompatible with this platform")
        );
    }
}
