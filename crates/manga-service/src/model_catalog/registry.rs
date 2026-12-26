use super::{Asset, Kind};
use artim_core::Repository;
use artim_modelscope::ModelScopeCheckout;
use artim_sync::{Download, ReadStore, Sync};
use std::{error::Error, path::Path, time::Duration};
use tokio::time::{sleep, timeout};

/// Artim canonicalizes its root. Use the original prefix in settings, including
/// portable Windows installs where canonical paths have a verbatim prefix.
pub(super) fn asset_path(
    repo: &Repository,
    directory: &Path,
    hash: &str,
) -> Result<std::path::PathBuf, Box<dyn Error>> {
    Ok(directory.join(repo.blob_path(hash)?.strip_prefix(repo.root())?))
}

/// The reader calls this on a cancellable background thread. Dropping a pull
/// future abandons the staged download without publishing a partial blob.
pub(super) fn run<T>(
    current: &dyn Fn() -> bool,
    work: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let cancelled = async {
            while current() {
                sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::select! {
            biased;
            _ = cancelled => Err("已取消模型请求".into()),
            result = work => result,
        }
    })
}

async fn pull(repo: Repository, kind: Kind, mode: Download<'_>) -> Result<(), Box<dyn Error>> {
    let store = ModelScopeCheckout::new(repo.root(), kind.repository(), None)
        .open_store()
        .await?;
    sync(repo, kind, &store, mode).await?;
    Ok(())
}

pub(super) async fn sync(
    repo: Repository,
    kind: Kind,
    source: &dyn ReadStore,
    mode: Download<'_>,
) -> artim_sync::Result<()> {
    let name = kind.repository();
    // Same remote identity as Artim's ms:// checkout, using its default branch and prefix.
    let identity = format!("ms://{name}\0master\0artim-files\0");
    Sync::from_repository(repo, &identity)
        .await?
        .pull(source, mode)
        .await?;
    Ok(())
}

pub(super) async fn refresh(root: &Path, kind: Kind) -> Result<(), String> {
    // A first-time SQLite initialization may block on disk sync. Keep that
    // work off the I/O executor and outside the remote request's timeout.
    let directory = root.join(kind.repository());
    let repo = tokio::task::spawn_blocking(move || Repository::open_or_init(directory))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    timeout(
        Duration::from_secs(20),
        pull(repo, kind, Download::Metadata),
    )
    .await
    .map_err(|_| "连接 ModelScope 超时".to_owned())?
    .map_err(|e| e.to_string())
}

pub(super) async fn install(root: &Path, kind: Kind, asset: &Asset) -> Result<(), Box<dyn Error>> {
    let directory = root.join(kind.repository());
    let repo = Repository::open(&directory)?;
    // The same Artim ID can acquire new content. Never silently install a
    // revision different from the one the user reviewed in the catalog.
    if repo.get(&asset.id)?.blake3 != asset.hash
        || asset_path(&repo, &directory, &asset.hash)? != asset.path
    {
        return Err("模型版本已变化，请刷新后重选".into());
    }
    if asset.path.try_exists()? {
        match repo.verify(&asset.id) {
            Ok(record) if record.blake3 == asset.hash => return Ok(()),
            Ok(_) => return Err("模型版本已变化，请刷新后重选".into()),
            Err(artim_core::Error::Blob {
                source: artim_core::blob::Error::Integrity { path },
            }) => {
                // Artim skips present blobs. Quarantine only a verified corrupt
                // regular file within this application's own registry.
                std::fs::rename(&path, path.with_extension("corrupt"))?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    timeout(
        Duration::from_secs(300),
        pull(repo, kind, Download::File(&asset.id)),
    )
    .await
    .map_err(|_| "下载超时，请重试")??;
    let record = Repository::open(&directory)?.verify(&asset.id)?;
    if record.blake3 != asset.hash {
        return Err("模型版本已变化，请刷新后重选".into());
    }
    Ok(())
}
