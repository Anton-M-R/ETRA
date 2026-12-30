//! All clients use the same commands and structured diagnostics.

use clap::{Parser, Subcommand, error::ErrorKind};
use engtrace::activity::{self, Event};
use engtrace::error::{Error, Result};
use engtrace::fields::{items, text};
use engtrace::graph::{Graph, differences};
use engtrace::json::{encode, parse};
use engtrace::model::{schema, split_pin};
use engtrace::store::{self, Store};
use engtrace::{electronics, kicad, sources};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

#[derive(Parser)]
#[command(
    version,
    about,
    after_help = "Output is JSON by default. Exit 0 means success, 1 means findings and 2 means invalid input or an operational error."
)]
struct Cli {
    /// Directory that contains the register.
    #[arg(long, default_value = ".", global = true)]
    root: PathBuf,
    /// Optional activity label. Filters activity queries. Never proves reviewer identity.
    #[arg(long, global = true, value_parser = activity::actor_label)]
    actor: Option<String>,
    /// Print the JSON reply on one line.
    #[arg(long, global = true)]
    compact: bool,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Inspect local activity for this checkout, including failed attempts.
    Activity(activity::Query),
    /// Create an empty register. Existing work keeps its current status.
    Init {
        /// Display name of the engineering project.
        #[arg(long)]
        name: String,
        /// Match native project files. Repeat for more patterns.
        #[arg(long, required = true, value_name = "GLOB")]
        control: Vec<String>,
        /// Omit transient files from discovery. Explicit bindings stay active.
        #[arg(long, value_name = "GLOB")]
        ignore: Vec<String>,
    },
    /// List record fields and accepted link targets.
    Schema { kind: Option<String> },
    /// Find a task by words, file, SKU, position or net. Show configuration candidates.
    Find(engtrace::context::Find),
    /// Propose structure, ownership and gaps from existing files. Read-only. Works before init.
    Scan(engtrace::scan::Scan),
    /// Brief an agent on a record or SCHEMATIC:REF. Use find to locate a target.
    Context(engtrace::context::Context),
    /// Find open questions, advertised draft investigations and overlapping work.
    Work(engtrace::work::Work),
    /// Read a project-relative KiCad XML netlist.
    Kicad { file: String },
    /// Save a JSON record or an ordered array of linked drafts from a file or stdin (-).
    Save {
        /// JSON file relative to the caller's directory. Use - for standard input.
        file: String,
        /// Record an explicit review. Without this flag the revision is a draft.
        #[arg(long, value_name = "NAME")]
        reviewed_by: Option<String>,
        /// Explain a title-only correction to a reviewed requirement. Keep existing pins.
        #[arg(long, requires = "reviewed_by", value_name = "REASON")]
        clarification: Option<String>,
        /// Validate and predict the resulting record without writing it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Record one review of specific unchanged drafts. This keeps all pins and runs.
    Approve {
        #[arg(required = true, value_name = "ID@REV")]
        pins: Vec<String>,
        /// Name of the reviewer for these exact revisions.
        #[arg(long, value_name = "NAME")]
        reviewed_by: String,
        /// Validate and preview the review without writing it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove unused revisions from the working set. Live references still fail.
    Retire {
        #[arg(required = true, value_name = "ID@REV")]
        pins: Vec<String>,
        /// Explain why the team stopped using these revisions.
        #[arg(long)]
        reason: String,
        /// Preview the retirement without writing it.
        #[arg(long)]
        dry_run: bool,
    },
    /// List current revisions.
    List {
        /// Show only this record kind. See engtrace schema for the vocabulary.
        #[arg(long)]
        kind: Option<String>,
    },
    /// Read one complete record, including imported values and fingerprints.
    Show { key: String },
    /// Read the editable fields and the expected base for the next save.
    Edit { key: String },
    /// Draft new revisions of the named consumers in dependency order.
    Repin {
        /// Move an exact input to a later revision of the same ID. Repeat as needed.
        #[arg(long, required = true, value_name = "ID@OLD=ID@NEW")]
        replace: Vec<String>,
        /// Current consumer pins. Review decisions, compatibility and evidence separately.
        #[arg(required_unless_present = "config", value_name = "ID@REV")]
        pins: Vec<String>,
        /// Preview eligible consumers in this selection. Requires --dry-run. Inspect manual work before applying.
        #[arg(
            long,
            requires = "dry_run",
            conflicts_with = "pins",
            value_name = "ID@REV"
        )]
        config: Option<String>,
        /// Show every proposed replacement without writing any records.
        #[arg(long)]
        dry_run: bool,
    },
    /// Show all revisions of an ID.
    History { key: String },
    /// Compare two revisions of one ID or the inputs of two configurations.
    Diff { before: String, after: String },
    /// Trace upstream reasons for a record or schematic:reference.
    Why {
        key: String,
        /// Follow only the inputs and decisions of this selection.
        #[arg(long)]
        config: Option<String>,
    },
    /// Find downstream consumers of a record or file.
    Impact {
        key: String,
        /// Limit the consumers to one configuration.
        #[arg(long)]
        config: Option<String>,
    },
    /// Read the graph. Each edge points to an input.
    Graph {
        key: Option<String>,
        /// Follow the selected variant and board compatibility decisions.
        #[arg(long)]
        config: Option<String>,
        /// Write Graphviz DOT text instead of the JSON envelope on success.
        #[arg(long)]
        dot: bool,
    },
    /// Read decision questions, objectives, assumptions and evidence for a configuration.
    Review {
        config: String,
        /// Include recorded observations, command arguments, tool and reviewer names.
        #[arg(long)]
        evidence_details: bool,
    },
    /// Export the current check and its supporting records as one offline HTML file.
    Report(engtrace::report::Report),
    /// Record an explicit check. Run the program after -- in the project directory.
    Run(engtrace::runner::Run),
    /// Inspect source coverage and review needs. Select a configuration for a release check.
    Check {
        /// Check one selection for release. Omit for the working register.
        #[arg(long)]
        config: Option<String>,
        /// Compare the policy and immutable files to a trusted Git commit.
        #[arg(long)]
        base: Option<String>,
        /// Report unchanged legacy gaps separately. For adoption only.
        #[arg(long, requires = "base", conflicts_with = "config")]
        incremental: bool,
    },
    /// Match requirements to passing evidence in a configuration.
    Matrix { config: String },
    /// Freeze a reviewed configuration at HEAD. Commit the new manifest afterwards.
    Release {
        /// New release name. Use the same syntax as a record ID.
        name: String,
        #[arg(value_name = "ID@REV")]
        config: String,
        /// Protect history and policy against this trusted Git commit.
        #[arg(long)]
        base: Option<String>,
    },
    /// Compare a release to its source commit without running project commands.
    Verify { name: String },
    /// List saved release manifests.
    Releases,
    /// Expand a BOM or configuration. Keep stock and actual installations separate.
    Bom {
        /// BOM or configuration ID, optionally with its exact revision.
        #[arg(required_unless_present = "release")]
        key: Option<String>,
        /// Rebuild the frozen BOM from a release commit.
        #[arg(long, conflicts_with_all = ["key", "variant", "stock", "built", "reprice"])]
        release: Option<String>,
        /// Select lines of a standalone BOM. A configuration sets its own variant.
        #[arg(long)]
        variant: Option<String>,
        /// Subtract a stock count before rounding the order to full packs.
        #[arg(long)]
        stock: Option<String>,
        /// Compare the plan with a build of this exact configuration.
        #[arg(long)]
        built: Option<String>,
        /// Use the latest reviewed offer for each unchanged part.
        #[arg(long)]
        reprice: bool,
    },
    /// Screen a substitution interval against a position's limits.
    Fit {
        #[arg(value_name = "SCHEMATIC:REF")]
        key: String,
        /// Candidate value in the position's unit, without a scale prefix.
        #[arg(long, allow_negative_numbers = true)]
        nominal: String,
        /// Unit used by the recorded limits.
        #[arg(long)]
        unit: String,
        /// Absolute spread or a percentage such as 1%.
        #[arg(long)]
        tolerance: String,
        /// Use the schematic revision selected by this configuration.
        #[arg(long)]
        config: Option<String>,
    },
}

impl Action {
    fn operation(&self) -> Option<&'static str> {
        Some(match self {
            Self::Init { .. } => "init",
            Self::Save { dry_run: false, .. } => "save",
            Self::Repin { dry_run: false, .. } => "repin",
            Self::Approve { dry_run: false, .. } => "approve",
            Self::Retire { dry_run: false, .. } => "retire",
            Self::Run(_) => "run",
            Self::Check { .. } => "check",
            Self::Release { .. } => "release",
            Self::Verify { .. } => "verify",
            _ => return None,
        })
    }
}

fn run(cli: &Cli, event: &mut Event) -> Result<(Value, Vec<Value>)> {
    let root = &cli.root;
    match &cli.command {
        Action::Activity(query) => return Ok((query.read(root, cli.actor.as_deref())?, vec![])),
        Action::Init {
            name,
            control,
            ignore,
        } => return Ok((store::init(root, name, control, ignore)?, vec![])),
        Action::Schema { kind } => return Ok((schema(kind.as_deref())?, vec![])),
        Action::Scan(scan) => return Ok((scan.read(root)?, vec![])),
        Action::Kicad { file } => {
            return Ok((
                kicad::positions(&std::fs::read(sources::path(root, file)?)?)?,
                vec![],
            ));
        }
        _ => (),
    }
    let store = Store::load(root)?;
    let mut diagnostics = Vec::new();
    let data = match &cli.command {
        Action::Init { .. }
        | Action::Schema { .. }
        | Action::Kicad { .. }
        | Action::Scan(_)
        | Action::Activity(_) => unreachable!(),
        Action::Save {
            file,
            reviewed_by,
            clarification,
            dry_run,
        } => {
            let raw = if file == "-" {
                let mut raw = Vec::new();
                io::stdin().read_to_end(&mut raw)?;
                raw
            } else {
                std::fs::read(file)?
            };
            let spec = parse(&raw)?;
            if let Value::Array(drafts) = spec {
                if reviewed_by.is_some() {
                    return Err(Error::invalid(
                        "An array saves drafts only. Inspect the exact pins before approval.",
                    ));
                }
                return Ok((store.save_drafts(drafts, *dry_run)?, vec![]));
            }
            let mut record = store.save(
                spec,
                reviewed_by.as_deref(),
                None,
                clarification.as_deref(),
                *dry_run,
            )?;
            event.record(&store, &record);
            if let Some(note) = store.next_export_review(&record) {
                record["export_review"] = note;
            }
            record
        }
        Action::Approve {
            pins,
            reviewed_by,
            dry_run,
        } => store.review(pins, store::Review::Approve(reviewed_by), *dry_run)?,
        Action::Retire {
            pins,
            reason,
            dry_run,
        } => store.review(pins, store::Review::Retire(reason), *dry_run)?,
        Action::Show { key } => store.records[&store.resolve(key)?].clone(),
        Action::Find(query) => query.read(&store)?,
        Action::Context(query) => return query.read(&store),
        Action::Work(query) => query.read(&store)?,
        Action::Repin {
            replace,
            pins,
            dry_run,
            config,
        } => match config {
            Some(pin) => engtrace::repin::preview(store, replace, pin)?,
            None => engtrace::repin::repin(store, replace, pins, *dry_run)?,
        },
        Action::Edit { key } => {
            let pin = store.resolve(key)?;
            let mut spec = store.records[&pin]["spec"].clone();
            spec["base"] = json!(pin);
            spec
        }
        Action::List { kind } => {
            if kind.is_some() {
                schema(kind.as_deref())?;
            }
            let graph = Graph::new(&store, None)?;
            Value::Array(
                store
                    .heads
                    .values()
                    .filter(|pin| kind.as_ref().is_none_or(|k| graph.spec(pin)["kind"] == *k))
                    .map(|pin| graph.node(pin))
                    .collect(),
            )
        }
        Action::History { key } => {
            let resolved = store.resolve(key)?;
            let (id, _) = split_pin(&resolved)?;
            let last = split_pin(&store.heads[id])?.1;
            Value::Array(
                (1..=last)
                    .map(|rev| store.records[&format!("{id}@{rev}")].clone())
                    .collect(),
            )
        }
        Action::Diff { before, after } => differences(&store, before, after)?,
        Action::Why { key, config } => {
            Graph::new(&store, config.as_deref())?.query("why", Some(key))?
        }
        Action::Impact { key, config } => {
            Graph::new(&store, config.as_deref())?.query("impact", Some(key))?
        }
        Action::Graph { key, config, .. } => {
            Graph::new(&store, config.as_deref())?.query("graph", key.as_deref())?
        }
        Action::Review {
            config,
            evidence_details,
        } => Graph::new(&store, Some(config))?.review(*evidence_details)?,
        Action::Report(options) => return options.write(&store),
        Action::Run(run) => {
            // Install process-wide handlers only in the single-command CLI.
            static STOP: AtomicBool = AtomicBool::new(false);
            #[cfg(unix)]
            for signal in [
                signal_hook::consts::SIGINT,
                signal_hook::consts::SIGTERM,
                signal_hook::consts::SIGHUP,
            ] {
                signal_hook::flag::register(signal, &STOP)?;
            }
            let result = run.execute(&store, event, &STOP)?;
            event.record(&store, &result.0);
            return Ok(result);
        }
        Action::Check {
            config,
            base,
            incremental,
        } => {
            let selected = config.as_deref().and_then(|key| store.resolve(key).ok());
            event.selection(selected.as_deref(), None);
            let (mut report, mut findings) = engtrace::checks::check(&store, config.as_deref())?;
            if let Some(base) = base {
                engtrace::repository::history(
                    &store,
                    base,
                    &mut report,
                    &mut findings,
                    *incremental,
                )?;
            }
            event.checked(&store, &report);
            return Ok((report, findings));
        }
        Action::Matrix { config } => {
            engtrace::checks::check(&store, Some(config))?.0["matrix"].take()
        }
        Action::Release { name, config, base } => {
            event.selection(Some(config), Some(name));
            return engtrace::releases::release(&store, name, config, base.as_deref(), event);
        }
        Action::Verify { name } => {
            event.selection(None, Some(name));
            event.verifying(&store, name);
            return engtrace::releases::verify(&store, name);
        }
        Action::Releases => Value::Array(
            store
                .releases
                .values()
                .map(|r| {
                    json!({
                        "name": r["name"],
                        "configuration": r["configuration"],
                        "commit": r["commit"]
                    })
                })
                .collect(),
        ),
        Action::Bom {
            release: Some(name),
            ..
        } => {
            let (mut baseline, diagnostics) = engtrace::releases::verify(&store, name)?;
            if !diagnostics.is_empty() {
                return Ok((
                    baseline.get_mut("bom").map(Value::take).unwrap_or_default(),
                    diagnostics,
                ));
            }
            if baseline["bom"].is_null() {
                return Err(Error::invalid("This configuration has no BOM"));
            }
            baseline["bom"].take()
        }
        Action::Bom {
            key,
            variant,
            stock,
            built,
            reprice,
            ..
        } => {
            let key = key
                .as_deref()
                .ok_or_else(|| Error::invalid("Select a BOM or configuration"))?;
            engtrace::bill(
                &store,
                key,
                variant.as_deref(),
                stock.as_deref(),
                built.as_deref(),
                *reprice,
            )?
        }
        Action::Fit {
            key,
            nominal,
            unit,
            tolerance,
            config,
        } => {
            let graph = Graph::new(&store, config.as_deref())?;
            let role = electronics::position(&graph, key)?;
            let interval = electronics::screen(&role, nominal, unit, tolerance, false)?;
            if interval["within_limits"] == false {
                diagnostics.push(json!({
                    "code": "range",
                    "message": "Tolerance interval exceeds the allowed range"
                }));
            }
            interval
        }
    };
    Ok((data, diagnostics))
}

fn dot(data: &Value) -> String {
    let mut output = String::from("digraph trace {\n  rankdir=LR;\n");
    for node in items(data, "nodes") {
        let label = format!(
            "{}  {} ({})\n{}",
            text(node, "pin"),
            text(node, "kind"),
            text(node, "state"),
            text(node, "title")
        );
        output.push_str(&format!("  {} [label={}];\n", node["pin"], json!(label)));
    }
    for edge in items(data, "edges") {
        output.push_str(&format!(
            "  {} -> {} [label={}];\n",
            edge["from"], edge["to"], edge["relation"]
        ));
    }
    output.push_str("}\n");
    output
}

fn reply(code: u8, data: Value, diagnostics: Vec<Value>, compact: bool) -> ExitCode {
    let response = json!({"format":1,"ok":code==0,"data":data,"diagnostics":diagnostics});
    if compact {
        let mut bytes = serde_json::to_vec(&response).expect("JSON response");
        bytes.push(b'\n');
        return output(code, &bytes);
    }
    output(code, &encode(&response))
}
fn output(code: u8, bytes: &[u8]) -> ExitCode {
    if let Err(e) = io::stdout().lock().write_all(bytes)
        && e.kind() != io::ErrorKind::BrokenPipe
    {
        return ExitCode::from(2);
    }
    ExitCode::from(code)
}

fn main() -> ExitCode {
    let mut cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if e.kind() == ErrorKind::DisplayHelp => return output(0, e.to_string().as_bytes()),
        Err(e) if e.kind() == ErrorKind::DisplayVersion => {
            let commit = option_env!("ENGTRACE_BUILD_COMMIT")
                .filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_hexdigit()))
                .unwrap_or("unrecorded");
            let version = format!(
                "{e}Release format {}\nBuild commit {commit}\n",
                engtrace::releases::FORMAT
            );
            return output(0, version.as_bytes());
        }
        Err(e) => {
            return reply(
                2,
                Value::Null,
                vec![Error::new("usage", e.to_string().trim()).diagnostic()],
                std::env::args_os()
                    .skip(1)
                    .take_while(|a| a != "--")
                    .any(|a| a == "--compact"),
            );
        }
    };
    cli.root = match cli.root.canonicalize() {
        Ok(path) => path,
        Err(e) => {
            return reply(
                2,
                Value::Null,
                vec![
                    Error::new(
                        "io",
                        format!("Cannot open --root {}: {e}", cli.root.display()),
                    )
                    .diagnostic(),
                ],
                cli.compact,
            );
        }
    };
    let mut event = Event::start(&cli.root, cli.command.operation(), cli.actor.as_deref());
    let result = run(&cli, &mut event);
    event.finish(&result);
    match result {
        Ok((data, _)) if matches!(cli.command, Action::Graph { dot: true, .. }) => {
            output(0, dot(&data).as_bytes())
        }
        Ok((data, diagnostics)) => reply(
            u8::from(!diagnostics.is_empty()),
            data,
            diagnostics,
            cli.compact,
        ),
        Err(e) => reply(2, Value::Null, vec![e.diagnostic()], cli.compact),
    }
}
