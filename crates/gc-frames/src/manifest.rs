//! Manifest reading, cache validity and Node-compatible file timestamps.
use serde_json::{Map, Value, json};
use std::path::Path;

/// Optional standard crop recorded by the extractor.
#[derive(Debug, Clone, PartialEq)]
pub struct Crop {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

/// Parsed frame manifest. Absent numeric dimensions remain absent for v1/default handling.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameManifest {
    /// Cache format version.
    pub version: f64,
    /// Frames per second, if present and numeric.
    pub fps: Option<f64>,
    /// Logical output width, if present and numeric.
    pub width: Option<f64>,
    /// Logical output height, if present and numeric.
    pub height: Option<f64>,
    /// Standard source crop, when present and well-formed.
    pub crop: Option<Crop>,
    /// Source modification time in milliseconds.
    pub source_mtime_ms: Option<f64>,
    /// Source file size in bytes.
    pub source_size: Option<f64>,
    /// Ordered filenames.
    pub frames: Vec<String>,
    /// A present, non-numeric source field never matches JS strict equality.
    pub invalid_source_fields: bool,
}
impl FrameManifest {
    /// Parses a manifest object. Invalid frame entries reject the manifest instead of throwing
    /// like JS `path.join`. Malformed dimensions are treated as absent.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let frames = obj
            .get("frames")?
            .as_array()?
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?;
        let num = |key: &str| obj.get(key).and_then(Value::as_f64);
        let crop = obj.get("crop").and_then(|v| {
            Some(Crop {
                x: v.get("x")?.as_f64()?,
                y: v.get("y")?.as_f64()?,
                w: v.get("w")?.as_f64()?,
                h: v.get("h")?.as_f64()?,
            })
        });
        Some(Self {
            version: num("version")?,
            fps: num("fps"),
            width: num("width"),
            height: num("height"),
            crop,
            source_mtime_ms: num("sourceMtimeMs"),
            source_size: num("sourceSize"),
            frames,
            invalid_source_fields: ["sourceMtimeMs", "sourceSize"]
                .iter()
                .any(|k| obj.get(*k).is_some_and(|v| !v.is_number())),
        })
    }
    /// Reconstructs the extractor's ordered JSON object, omitting absent optional fields.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("version".into(), json!(self.version));
        for (name, value) in [
            ("fps", self.fps),
            ("width", self.width),
            ("height", self.height),
        ] {
            if let Some(value) = value {
                obj.insert(name.into(), json!(value));
            }
        }
        if let Some(c) = &self.crop {
            obj.insert("crop".into(), json!({"x":c.x,"y":c.y,"w":c.w,"h":c.h}));
        }
        if let Some(value) = self.source_mtime_ms {
            obj.insert("sourceMtimeMs".into(), json!(value));
        }
        if let Some(value) = self.source_size {
            obj.insert("sourceSize".into(), json!(value));
        }
        obj.insert("frames".into(), json!(self.frames));
        Value::Object(obj)
    }
    /// Whether the JS extractor would reuse the cache for this source and output geometry.
    #[must_use]
    #[expect(
        clippy::float_cmp,
        reason = "JavaScript strict equality requires exact numeric comparison"
    )]
    pub fn is_reusable(
        &self,
        fps: f64,
        width: f64,
        height: f64,
        source: &SourceStat,
        dir: &Path,
    ) -> bool {
        self.version == 2.0
            && self.fps == Some(fps)
            && self.width == Some(width)
            && self.height == Some(height)
            && !self.invalid_source_fields
            && self.source_size.is_none_or(|v| v == source.size)
            && self.source_mtime_ms.is_none_or(|v| v == source.mtime_ms)
            && !self.frames.is_empty()
            && self.frames.iter().all(|f| crate::js_join(dir, f).exists())
    }
}

/// Reads `.manifest.json` through the shared JS-compatible JSON reader.
#[must_use]
pub fn read_manifest(dir: &Path) -> Option<FrameManifest> {
    FrameManifest::from_value(&gc_core::json::read_json(&dir.join(".manifest.json"))?)
}

/// Node-compatible numeric source metadata.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceStat {
    /// File size in bytes as a JavaScript number.
    pub size: f64,
    /// Modification time in milliseconds as a JavaScript number.
    pub mtime_ms: f64,
}
impl SourceStat {
    /// Converts Unix metadata using Node's separate seconds and nanoseconds calculation.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "Node Number uses IEEE-754 conversion"
    )]
    pub fn from_metadata(meta: &std::fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self {
            size: meta.size() as f64,
            mtime_ms: mtime_ms(meta.mtime(), meta.mtime_nsec()),
        }
    }
}

/// Computes Node's `statSync().mtimeMs` from Unix seconds and subsecond nanoseconds.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "matches JavaScript Number conversion"
)]
pub fn mtime_ms(sec: i64, nsec: i64) -> f64 {
    (sec as f64) * 1e3 + (nsec as f64) / 1e6
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reusable_requires_exact_fields_and_existing_nonempty_frames() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.png"), b"x").unwrap();
        let mut m = FrameManifest::from_value(
            &json!({"version":2,"fps":24,"width":392,"height":252,"frames":["a.png"]}),
        )
        .unwrap();
        let source = SourceStat {
            size: 2.0,
            mtime_ms: 3.5,
        };
        assert!(m.is_reusable(24.0, 392.0, 252.0, &source, dir.path()));
        m.source_size = Some(3.0);
        assert!(!m.is_reusable(24.0, 392.0, 252.0, &source, dir.path()));
        m.source_size = Some(2.0);
        m.source_mtime_ms = Some(3.5);
        assert!(m.is_reusable(24.0, 392.0, 252.0, &source, dir.path()));
        m.frames.push("missing.png".into());
        assert!(!m.is_reusable(24.0, 392.0, 252.0, &source, dir.path()));
        m.frames.clear();
        assert!(!m.is_reusable(24.0, 392.0, 252.0, &source, dir.path()));
    }
    #[test]
    fn ordered_object_and_present_null_stat() {
        let m = FrameManifest::from_value(&json!({"version":2,"fps":24,"width":392,"height":252,"sourceSize":null,"frames":["x"]})).unwrap();
        assert!(m.invalid_source_fields);
        assert_eq!(
            m.to_value()
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["version", "fps", "width", "height", "frames"]
        );
    }
    #[test]
    fn full_manifest_uses_extractor_key_order() {
        let value = json!({"version":2,"fps":24,"width":392,"height":252,"crop":{"x":40,"y":0,"w":560,"h":360},"sourceMtimeMs":1_796_819_423_573.732_2,"sourceSize":123,"frames":["001.png"]});
        let m = FrameManifest::from_value(&value).unwrap();
        assert_eq!(
            m.to_value()
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "version",
                "fps",
                "width",
                "height",
                "crop",
                "sourceMtimeMs",
                "sourceSize",
                "frames"
            ]
        );
        assert_eq!(
            m.source_mtime_ms.unwrap().to_bits(),
            value["sourceMtimeMs"].as_f64().unwrap().to_bits()
        );
    }
    #[test]
    fn malformed_manifest_fields_have_explicit_fallbacks() {
        let value = json!({"version":2,"fps":"12","width":"392","height":true,"crop":{"x":"bad"},"sourceSize":null,"frames":["001.png"]});
        let m = FrameManifest::from_value(&value).unwrap();
        assert_eq!((m.fps, m.width, m.height), (None, None, None));
        assert!(m.crop.is_none());
        assert!(m.invalid_source_fields);
        assert!(m.to_value().get("crop").is_none());
        assert!(m.to_value().get("sourceSize").is_none());
        assert!(FrameManifest::from_value(&json!({"version":2,"frames":["a",7]})).is_none());
    }
    #[test]
    fn metadata_uses_its_unix_fields() {
        use std::os::unix::fs::MetadataExt;
        let f = tempfile::NamedTempFile::new().unwrap();
        let m = f.as_file().metadata().unwrap();
        assert_eq!(
            SourceStat::from_metadata(&m).mtime_ms.to_bits(),
            mtime_ms(m.mtime(), m.mtime_nsec()).to_bits()
        );
    }
}
