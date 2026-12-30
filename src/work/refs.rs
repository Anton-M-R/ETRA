//! Read the register from each published commit. Native files stay in Git.
//! All impact and repeat advice uses the common design, before the edits.
use super::{Scope, Work, comparisons, graph, id, investigation, investigations, questions};
use crate::checks::owner_pins;
use crate::error::{Error, Result, ensure};
use crate::fields::{names, text};
use crate::graph::{Edges, Graph, Pins};
use crate::repository::{POLICY, Tree, common_base};
use crate::sources;
use crate::store::Store;
use serde_json::{Value, json};

fn register(tree: &Tree, root: &std::path::Path) -> Result<Store> {
    ensure!(
        tree.entries.contains_key(POLICY),
        "base-project",
        "No register at this project path in {}",
        tree.commit
    );
    // Only the graph and policy are used. Do not check native files here.
    tree.load_register(&mut tree.blobs()?, root)
}

fn owners(g: &Graph) -> Edges {
    let mut files = Edges::new();
    for pin in owner_pins(g) {
        for path in g.store.records[&pin]["hashes"].as_object().unwrap().keys() {
            files.entry(path.clone()).or_default().insert(pin.clone());
        }
    }
    files
}

struct Base<'a> {
    tree: &'a Tree,
    graph: &'a Graph<'a>,
    owners: Edges,
}

impl Base<'_> {
    // Independent trials can use different result IDs. Only pair the same
    // procedure on the same set of logical subjects. This grants no credit.
    fn same_check(&self, result: &Value) -> Pins {
        let subjects = |s: &Value| {
            names(s, "subjects")
                .map(|p| id(p).to_owned())
                .collect::<Pins>()
        };
        let expected = subjects(result);
        self.graph
            .consumers
            .get(text(result, "test"))
            .into_iter()
            .flatten()
            .filter(|p| self.graph.active.contains(*p))
            .filter(|p| {
                let old = self.graph.spec(p);
                old["kind"] == "evidence"
                    && old["test"] == result["test"]
                    && subjects(old) == expected
            })
            .cloned()
            .collect()
    }

    fn files(&self, g: &Graph, side: Option<&Tree>, scope: &mut Scope) -> Result<Vec<Value>> {
        let here = &g.store.policy;
        let before = &self.graph.store.policy;
        let mut owned = owners(g);
        for (file, pins) in &self.owners {
            owned
                .entry(file.clone())
                .or_default()
                .extend(pins.iter().cloned());
        }
        let controlled = |p: &String| here.controls(p) || before.controls(p);
        let mut paths: Pins = self
            .tree
            .entries
            .keys()
            .filter(|p| controlled(p))
            .cloned()
            .collect();
        paths.extend(owned.keys().cloned());
        let mut blobs = None;
        if let Some(tree) = side {
            paths.extend(tree.entries.keys().filter(|p| controlled(p)).cloned());
        } else {
            paths.extend(here.inventory(&g.store.root)?);
            if scope.policy_changed {
                paths.extend(before.inventory(&g.store.root)?);
            }
            blobs = Some(self.tree.blobs()?);
        }
        let mut changed = Vec::new();
        for path in paths {
            let original = self.tree.entries.get(&path);
            let (exists, same) = if let Some(tree) = side {
                let next = tree.entries.get(&path);
                (
                    next.is_some(),
                    original
                        .zip(next)
                        .is_some_and(|(a, b)| a.regular && b.regular && a.oid == b.oid),
                )
            } else {
                let file = sources::path(&g.store.root, &path)?;
                (
                    file.try_exists()?,
                    blobs.as_mut().unwrap().matches(&file, original)?,
                )
            };
            let change = match (original.is_some(), exists) {
                (true, true) if !same => "modified",
                (true, false) => "removed",
                (false, true) => "added",
                _ => continue,
            };
            scope.paths.insert(path.clone());
            let pins = owned.remove(&path).unwrap_or_default();
            if pins.is_empty() {
                scope.unowned.insert(path.clone());
            }
            scope.ids.extend(pins.iter().map(|p| id(p).to_owned()));
            changed.push(json!({"path":path,"change":change,"owners":pins}));
        }
        Ok(changed)
    }

    fn side(&self, name: &str, g: &Graph, tree: Option<&Tree>) -> Result<(Value, Scope)> {
        let before = self.graph.store;
        let after = g.store;
        let mut scope = Scope {
            name: name.to_owned(),
            policy_changed: before.policy.digest != after.policy.digest,
            ..Scope::default()
        };
        let mut records = Vec::new();
        let mut mapped_results = Pins::new();
        for (pin, old) in &before.records {
            if !after.records.contains_key(pin) {
                scope.ids.insert(id(pin).into());
                scope.revisions.insert(pin.clone(), String::new());
                records.push(json!({"pin":pin,"change":"removed","kind":old["spec"]["kind"]}));
            }
        }
        for (pin, record) in &after.records {
            let change = match before.records.get(pin) {
                Some(old) if old == record => continue,
                Some(old) if old["digest"] != record["digest"] => "rewritten",
                Some(_) => "review",
                None => "added",
            };
            let key = id(pin);
            scope.ids.insert(key.into());
            // A new contributor can already share a limit even though no
            // consumer or result for its new ID exists in the common base.
            if after.heads[key] == *pin {
                scope.collect_inputs(g, pin);
            }
            scope
                .revisions
                .insert(pin.clone(), text(record, "digest").to_owned());
            let mut row = g.node(pin);
            if change == "review" && before.records[pin]["state"] == "draft" {
                if record["state"] == "reviewed" {
                    scope.approvals.insert(pin.clone());
                }
                if record.get("retirement").is_some() {
                    scope.withdrawals.insert(pin.clone());
                }
            }
            let spec = g.spec(pin);
            if spec["kind"] == "challenge" {
                scope
                    .question_targets
                    .insert(id(text(spec, "target")).into());
            }
            if let Some(prior) = spec["replaces"].as_str() {
                scope.predecessors.insert(id(prior).into());
            }
            if spec["kind"] == "evidence" {
                row["test"] = spec["test"].clone();
                row["subjects"] = spec["subjects"].clone();
                let matches = self.same_check(spec);
                if !matches.is_empty() && after.heads[key] == *pin {
                    mapped_results.insert(key.to_owned());
                    scope.affected.extend(matches.iter().cloned());
                }
                row["same_check_as"] = json!(matches);
            }
            row["change"] = json!(change);
            row["before"] = json!(before.heads.get(key));
            records.push(row);
        }
        let mut announced = Vec::new();
        for pin in investigations(after)
            .filter(|p| scope.revisions.contains_key(*p))
            .cloned()
            .collect::<Pins>()
        {
            scope.announce(g, &pin);
            announced.push(investigation(g, &pin));
        }
        let files = self.files(g, tree, &mut scope)?;
        scope.trace(self.graph)?;
        scope.unknown.retain(|key| !mapped_results.contains(key));
        // New announcement IDs are expected to be absent in the common design.
        // Keep any of their intended targets which could not be located.
        for plan in &announced {
            scope.unknown.remove(id(text(plan, "pin")));
        }
        let data = json!({"name":name,"commit":tree.map(|t|&t.commit),"records":records,"files":files,
            "policy_changed":scope.policy_changed,"investigations":announced,
            "unowned":scope.unowned,"unmapped":scope.unknown});
        Ok((data, scope))
    }
}

fn at(side: &str, commit: &str, mut error: Error) -> Error {
    error.message = format!("Could not compare {side} at {commit}. {}", error.message);
    error
}

pub(super) fn compare(query: &Work, store: &Store) -> Result<Value> {
    let mut names = Pins::from(["working".into()]);
    for name in &query.with {
        ensure!(
            names.insert(name.clone()),
            "invalid",
            "Duplicate or reserved side name: {name}"
        );
    }
    let (base, tips) = common_base(&store.root, query.base.as_deref(), &query.with)?;
    let tree = Tree::read(&store.root, &base)?;
    let original = register(&tree, &store.root).map_err(|e| at("the common base", &base, e))?;
    let g =
        graph(&original, query.config.as_deref()).map_err(|e| at("the common base", &base, e))?;
    let reference = Base {
        tree: &tree,
        owners: owners(&g),
        graph: &g,
    };
    let working = graph(store, g.config.as_deref())?;
    let mut sides = Vec::new();
    let mut scopes = Vec::new();
    let mut add = |(row, scope): (Value, Scope)| {
        sides.push(row);
        if !scope.ids.is_empty() || !scope.paths.is_empty() || scope.policy_changed {
            scopes.push(scope);
        }
    };
    add(reference.side("working", &working, None)?);
    for (name, tip) in query.with.iter().zip(&tips[1..]) {
        let load = || {
            let tree = Tree::read(&store.root, tip)?;
            let branch = register(&tree, &store.root)?;
            reference.side(name, &graph(&branch, None)?, Some(&tree))
        };
        add(load().map_err(|e| at(name, tip, e))?);
    }
    Ok(json!({"base":base,"head":tips[0],"configuration":g.config,
        "questions":questions(&working)?,"sides":sides,"comparisons":comparisons(&g,&scopes),
        "visibility":"Local working files and named commits at this project path only. Questions are local. Impact uses the base links. Recheck the combined work."}))
}
