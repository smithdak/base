use std::path::Path;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::cli::{RegistryArgs, RegistryCommand};
use crate::registry::{VendorReport, VerifyReport};

use super::print_json;

pub fn run(directory: &Path, args: RegistryArgs, json: bool) -> Result<()> {
    match args.command {
        RegistryCommand::Index {
            from,
            verify,
            public_keys,
        } => {
            if from.is_none() && !verify {
                bail!(
                    "provide `--from <path>` to vendor an index, `--verify` to check the vendored one, or both"
                );
            }
            let vendor = match &from {
                Some(source) => Some(crate::registry::vendor(source, directory)?),
                None => None,
            };
            let verified = if verify {
                Some(crate::registry::verify(directory, &public_keys)?)
            } else {
                None
            };
            let report = IndexReport {
                vendor,
                verify: verified,
            };
            if json {
                return print_json(&report);
            }
            if let Some(vendor) = &report.vendor {
                println!(
                    "vendored registry from {} (commit {}) index {} ({} packs)",
                    vendor.source,
                    vendor.commit.as_deref().unwrap_or("unknown"),
                    vendor.index_sha256,
                    vendor.packs
                );
            }
            if let Some(verified) = &report.verify {
                println!(
                    "verified index v{} ({} packs, {} versions) sha256:{}",
                    verified.index_version,
                    verified.packs,
                    verified.versions,
                    verified.index_sha256
                );
                match &verified.signature {
                    crate::registry::IndexSignature::Unsigned => println!("  signature: unsigned"),
                    crate::registry::IndexSignature::UnverifiedNoKey { key_id } => {
                        println!("  signature: signed by {key_id} (unverified — pass --public-key)")
                    }
                    crate::registry::IndexSignature::Verified { key_id } => {
                        println!("  signature: verified ({key_id})")
                    }
                }
            }
            Ok(())
        }
        RegistryCommand::Publish {
            pack,
            index,
            key_file,
            dry_run,
        } => {
            let index_dir = index.unwrap_or_else(|| directory.join(".base/registry/index"));
            let key = crate::attest::load_secret_key(key_file.as_deref())?;
            let report = crate::registry::publish(&pack, &index_dir, &key, dry_run)?;
            if json {
                return print_json(&report);
            }
            println!(
                "{} pack {}@{} into index v{} ({}), key {}",
                if report.dry_run {
                    "would publish"
                } else {
                    "published"
                },
                report.pack,
                report.version,
                report.index_version,
                report.digest,
                report.key_id
            );
            println!("  pack path: {}", report.pack_path);
            if report.dry_run {
                println!("  dry run: nothing was written");
            }
            Ok(())
        }
    }
}

#[derive(Debug, Serialize)]
struct IndexReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    vendor: Option<VendorReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verify: Option<VerifyReport>,
}
