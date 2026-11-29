use anyhow::Result;
use clap::CommandFactory;
use serde::Serialize;

use crate::cli::{Cli, CompletionsArgs};

use super::print_json;

#[derive(Debug, Serialize)]
struct CompletionsReport {
    shell: String,
    script: String,
}

pub fn run(args: CompletionsArgs, json: bool) -> Result<()> {
    let mut command = Cli::command();
    let bin_name = command.get_name().to_owned();
    let mut buffer = Vec::new();
    clap_complete::generate(args.shell, &mut command, bin_name, &mut buffer);
    let script = String::from_utf8(buffer)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());

    if json {
        print_json(&CompletionsReport {
            shell: args.shell.to_string(),
            script,
        })
    } else {
        print!("{script}");
        Ok(())
    }
}
