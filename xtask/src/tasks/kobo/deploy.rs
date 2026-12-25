//! `cadmuscli kobo deploy` — build the docs site and the test feature set,
//! assemble `dist/`, and sync it to the device.
//!
//! The docs build lock is held from the start of the docs build until `dist/`
//! is assembled, so a concurrent docs build cannot replace `website/out/`
//! before it is packaged.
//!
//! With `--restart` the same authenticated connection then restarts Cadmus,
//! so a deploy and the relaunch it needs stay one command.

use anyhow::Result;

use crate::blocking;
use crate::tasks::build_kobo::{self, BuildKoboArgs};
use crate::tasks::dist::{self, DistArgs};
use crate::tasks::docs::{self, DocsArgs};
use crate::tasks::util::workspace;

use super::ssh;
use super::{DeployArgs, INSTALL_DIR, deploy_features, restart, rsync};

/// Builds the docs and the binary, assembles, syncs, and optionally restarts.
pub(crate) async fn run(args: DeployArgs) -> Result<()> {
    let settings = ssh::resolve(&args.ssh).await?;
    let features = deploy_features(args.features.as_deref())?;
    let root = blocking(workspace::root).await?;
    let build_root = root.clone();

    blocking(move || {
        let docs_lock = docs::lock(&build_root)?;

        println!("Building the docs site…");
        docs::build(&build_root, &DocsArgs { epub_only: false }, &docs_lock)?;

        println!("Building {features} for ARM…");
        build_kobo::run(BuildKoboArgs {
            features: Some(features),
        })?;

        dist::assemble(&build_root, &DistArgs { test: false }, &docs_lock)
    })
    .await?;

    println!("Syncing dist/ to {} ({INSTALL_DIR})…", settings.host());
    let mut handle = ssh::connect(&settings).await?;
    rsync::run(&mut handle, &root.join("dist"), INSTALL_DIR).await?;

    if args.restart {
        restart::restart(&mut handle, settings.host()).await
    } else {
        println!(
            "Deployed to {}. The running process still uses the old binary until restart.",
            settings.host()
        );
        Ok(())
    }
}
