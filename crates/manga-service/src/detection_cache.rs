use manga_core::Rect;
use manga_inference::Detection;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) type Hash = [u8; 32];

pub(crate) fn file_hash(path: &Path) -> std::io::Result<Hash> {
    let mut file = fs::File::open(path)?;
    let mut buffer = [0; 64 * 1024];
    let mut hash = Sha256::new();
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hash.finalize().into());
        }
        hash.update(&buffer[..read]);
    }
}

pub(crate) fn detection_key(image: &[u8], model: Hash, confidence: f32, nms: f32) -> Hash {
    let mut hash = Sha256::new();
    // Bump this when detector preprocessing or the output contract changes.
    hash.update(b"mangarita/detection/v1");
    hash.update(Sha256::digest(image));
    hash.update(model);
    hash.update(confidence.to_bits().to_le_bytes());
    hash.update(nms.to_bits().to_le_bytes());
    hash.finalize().into()
}

pub(crate) struct DetectionCache {
    pub(crate) path: PathBuf,
    connection: Connection,
}

impl DetectionCache {
    pub(crate) fn open(path: &Path) -> Option<Self> {
        fs::create_dir_all(path.parent()?).ok()?;
        let connection = Connection::open(path).ok()?;
        connection.busy_timeout(Duration::from_millis(150)).ok()?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS detections (
                cache_key BLOB NOT NULL UNIQUE,
                regions TEXT NOT NULL
            );",
            )
            .ok()?;
        Some(Self {
            path: path.into(),
            connection,
        })
    }

    pub(crate) fn get(&self, key: &Hash) -> Option<Vec<Detection>> {
        let raw: String = self
            .connection
            .query_row(
                "SELECT regions FROM detections WHERE cache_key = ?1",
                [key.as_slice()],
                |row| row.get(0),
            )
            .optional()
            .ok()??;
        let records: Vec<(Rect, f32)> = serde_json::from_str(&raw).ok()?;
        Some(
            records
                .into_iter()
                .map(|(rect, confidence)| Detection { rect, confidence })
                .collect(),
        )
    }

    pub(crate) fn put(&mut self, key: &Hash, regions: &[Detection]) -> Option<()> {
        let records: Vec<_> = regions.iter().map(|d| (d.rect, d.confidence)).collect();
        let payload = serde_json::to_string(&records).ok()?;
        let transaction = self.connection.transaction().ok()?;
        transaction
            .execute(
                "INSERT OR REPLACE INTO detections(cache_key, regions) VALUES (?1, ?2)",
                params![key.as_slice(), payload],
            )
            .ok()?;
        transaction
            .execute(
                "DELETE FROM detections WHERE rowid <= (
                SELECT rowid FROM detections ORDER BY rowid DESC LIMIT 1 OFFSET 4096
            )",
                [],
            )
            .ok()?;
        transaction.commit().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_boxes_and_empty_results_with_content_based_invalidation() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("detections.sqlite3");
        let model = [3; 32];
        let key = detection_key(b"image bytes", model, 0.25, 0.65);
        let negative = detection_key(b"blank image", model, 0.25, 0.65);
        let detection = Detection {
            rect: Rect([1., 2., 9., 10.]),
            confidence: 0.75,
        };
        {
            let mut cache = DetectionCache::open(&path).unwrap();
            cache.put(&key, std::slice::from_ref(&detection)).unwrap();
            cache.put(&negative, &[]).unwrap();
        }
        let cache = DetectionCache::open(&path).unwrap();
        let result = cache.get(&key).unwrap();
        assert_eq!(result[0].rect, detection.rect);
        assert_eq!(result[0].confidence, detection.confidence);
        assert!(cache.get(&negative).unwrap().is_empty());
        assert!(
            cache
                .get(&detection_key(b"new image", model, 0.25, 0.65))
                .is_none()
        );
        assert!(
            cache
                .get(&detection_key(b"image bytes", [4; 32], 0.25, 0.65))
                .is_none()
        );
        assert!(
            cache
                .get(&detection_key(b"image bytes", model, 0.3, 0.65))
                .is_none()
        );
    }
}
