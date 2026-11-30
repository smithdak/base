use std::path::Path;

use anyhow::Result;

use crate::attest::{generate_keypair, write_key_files};
use crate::cli::KeygenArgs;

use super::print_json;

pub fn run(start: &Path, args: KeygenArgs, json: bool) -> Result<()> {
    let kp = generate_keypair(args.label);
    let written = if let Some(out_path) = &args.out {
        let resolved = if out_path.is_relative() {
            start.join(out_path)
        } else {
            out_path.clone()
        };
        let (sec, pubp) = write_key_files(&resolved, args.force, &kp)?;
        Some((sec, pubp))
    } else {
        None
    };

    if json {
        return print_json(&serde_json::json!({
            "key_id": kp.key_id,
            "label": kp.label,
            "public_key": kp.public_key,
            "secret_key": kp.secret_key,
            "secret_file": written.as_ref().map(|(s, _)| s.display().to_string()),
            "public_file": written.as_ref().map(|(_, p)| p.display().to_string()),
        }));
    }

    println!("Generated Ed25519 attestation keypair: {}", kp.key_id);
    if let Some((sec, pubp)) = written {
        println!("Secret key (keep private): {}", sec.display());
        println!("Public key (share freely): {}", pubp.display());
    } else {
        println!("Public key: {}", kp.public_key);
        println!("Secret key: {}", kp.secret_key);
    }
    Ok(())
}
