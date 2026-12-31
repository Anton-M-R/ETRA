use anyhow::Result;
use clap::{Parser, Subcommand};
use etrad::Project;
use serde_json::{Value, json};
use std::io;
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about)]
enum Cli {
    /// Initialize a separate project in a new directory.
    Create { store: PathBuf },
    /// Run one local operation on an existing store.
    Open {
        store: PathBuf,
        #[command(subcommand)]
        operation: Operation,
    },
}

#[derive(Subcommand)]
enum Operation {
    /// List all drafts in commit order, including superseded heads.
    List,
    /// Inspect the file manifest of an exact checkpoint.
    Show { checkpoint: String },
    /// Save a complete scratch tree. Supply --expected to continue a proposal.
    Capture {
        proposal: String,
        tree: PathBuf,
        #[arg(long)]
        request_id: String,
        #[arg(long)]
        expected: Option<String>,
    },
    /// Start a new proposal with the files of an exact checkpoint.
    Branch {
        proposal: String,
        from: String,
        #[arg(long)]
        request_id: String,
    },
    /// Write independent files to a new directory.
    Restore {
        checkpoint: String,
        destination: PathBuf,
    },
}

fn execute() -> Result<Value> {
    let (project, mut response) = match Cli::parse() {
        Cli::Create { store } => (Project::create(&store)?, json!({})),
        Cli::Open { store, operation } => {
            let mut project = Project::open(&store)?;
            let result = match operation {
                Operation::List => project.list()?,
                Operation::Show { checkpoint } => project.show(&checkpoint)?,
                Operation::Capture {
                    proposal,
                    tree,
                    request_id,
                    expected,
                } => project.capture(&request_id, &proposal, &tree, expected.as_deref())?,
                Operation::Branch {
                    proposal,
                    from,
                    request_id,
                } => project.branch(&request_id, &proposal, &from)?,
                Operation::Restore {
                    checkpoint,
                    destination,
                } => project.restore(&checkpoint, &destination)?,
            };
            (project.id().to_owned(), result)
        }
    };
    response["protocol"] = json!(1);
    response["project"] = json!(project);
    Ok(response)
}

fn main() -> Result<()> {
    let result = execute()?;
    serde_json::to_writer(io::stdout().lock(), &result)?;
    println!();
    Ok(())
}
