use anyhow::Result;
use clap::{Parser, Subcommand};
use etrad::Project;
use rustix::io::Errno;
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use std::{fmt, io, thread};

#[derive(Parser)]
#[command(version, about)]
enum Cli {
    /// Initialize a separate project in a new directory.
    Create { store: PathBuf },
    /// Run one local owner request from stdin as JSON.
    Api { store: PathBuf },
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
    /// Compare a saved bill with availability in the owner's stock store.
    Bill {
        checkpoint: String,
        #[arg(long)]
        stock: PathBuf,
    },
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

// A Value alone would silently retain the last occurrence of a repeated key.
struct Request(Value);

impl<'de> Deserialize<'de> for Request {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        input.deserialize_any(Json)
    }
}

struct Json;

impl<'de> Visitor<'de> for Json {
    type Value = Request;

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("JSON without duplicate keys")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Request, M::Error> {
        let mut object = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if object.contains_key(&key) {
                return Err(M::Error::custom(format!("duplicate key: {key}")));
            }
            object.insert(key, map.next_value::<Request>()?.0);
        }
        Ok(Request(Value::Object(object)))
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Request, S::Error> {
        let mut values = Vec::new();
        while let Some(Request(value)) = seq.next_element()? {
            values.push(value);
        }
        Ok(Request(Value::Array(values)))
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<Request, E> {
        Ok(Request(value.into()))
    }
    fn visit_str<E: Error>(self, value: &str) -> Result<Request, E> {
        Ok(Request(value.into()))
    }
    fn visit_i64<E: Error>(self, value: i64) -> Result<Request, E> {
        Ok(Request(value.into()))
    }
    fn visit_u64<E: Error>(self, value: u64) -> Result<Request, E> {
        Ok(Request(value.into()))
    }
    fn visit_f64<E: Error>(self, value: f64) -> Result<Request, E> {
        Ok(Request(value.into()))
    }
    fn visit_unit<E: Error>(self) -> Result<Request, E> {
        Ok(Request(Value::Null))
    }
}

const LOCK_WAIT: Duration = Duration::from_secs(3);
const MAX_WAIT: Duration = Duration::from_secs(12);

fn open_store(store: &Path, max_wait: Duration) -> Result<Project> {
    let start = Instant::now();
    let limit = start + max_wait;
    let mut deadline = start + LOCK_WAIT;
    let mut last_write = SystemTime::now();
    loop {
        let error = match Project::open(store) {
            Ok(project) => return Ok(project),
            Err(error) => error,
        };
        // Retry only flock contention. A later open error can follow store recovery.
        if error.downcast_ref::<&str>() != Some(&"store busy")
            || error.downcast_ref::<Errno>() != Some(&Errno::WOULDBLOCK)
        {
            return Err(error);
        }
        let now = Instant::now();
        if now >= limit {
            return Err(error);
        }
        if now >= deadline {
            // A newer database timestamp only grants more time to wait for the lock.
            let Ok(modified) = store
                .join("project.sqlite")
                .symlink_metadata()
                .and_then(|m| m.modified())
            else {
                return Err(error);
            };
            if modified <= last_write {
                return Err(error);
            }
            last_write = modified;
            deadline = (now + LOCK_WAIT).min(limit);
        }
        // Poll more often as the request ages so new arrivals have less advantage.
        let age = (now - start).as_millis() / 500;
        let delay = Duration::from_millis(8) / (1 << age.min(4));
        thread::sleep(delay.min(deadline - now));
    }
}

fn execute() -> Result<Value> {
    let (project, mut response) = match Cli::parse() {
        Cli::Create { store } => (Project::create(&store)?, json!({})),
        Cli::Api { store } => {
            let Request(request) = serde_json::from_reader(io::stdin().lock())?;
            let max_wait = match request["op"].as_str() {
                Some("pause" | "observe") => LOCK_WAIT,
                _ => MAX_WAIT,
            };
            return open_store(&store, max_wait)?.api(&request);
        }
        Cli::Open { store, operation } => {
            let mut project = open_store(&store, MAX_WAIT)?;
            let result = match operation {
                Operation::List => project.list()?,
                Operation::Show { checkpoint } => project.show(&checkpoint)?,
                Operation::Bill { checkpoint, stock } => {
                    project.current_bill(&checkpoint, &Project::open(&stock)?)?
                }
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
