// Static data only. Project strings are always text, never markup or URLs.
"use strict";
const $ = selector => document.querySelector(selector);
const report = JSON.parse($("#snapshot").textContent, (_,v,raw) =>
  Number.isInteger(v) && !Number.isSafeInteger(v) ? raw?.source || "See CLI for exact value" : v);
const {configuration, check, diagnostics, review, graph, bill, branches, activity} = report;
const records = new Map([...report.related, ...graph.nodes].map(row => [row.pin, row]));
const evidence = new Map((review?.evidence || []).map(row => [row.pin,row]));
const active = new Set(check.pins), pending = new Set(check.needs_review);
const selected = records.get(configuration);
const inputs = new Map(), consumers = new Map(), placements = new Map();
const positions = new Map(Object.entries(report.positions));
const offers = new Map((bill?.totals || []).map(x => [x.item,x]));
const alternateFor = new Map(), latestFor = new Map();
function add(map, key, value) {
  if (!map.has(key)) map.set(key,[]);
  map.get(key).push(value);
}
for (const edge of graph.edges) {
  add(inputs,edge.from,edge);
  add(consumers,edge.to,edge);
}
for (const line of bill?.lines || []) {
  add(placements,line.item,line);
  for(const other of line.alternatives) add(alternateFor,other,line);
  if (line.position) {
    positions.set(line.position,line.details);
    add(placements,line.position,line);
  }
}
for (const row of report.repriced?.totals||[]) {
  for(const pin of row.design_items||[row.item]) {
    if(pin!==row.price_basis) latestFor.set(pin,row.price_basis);
  }
}
const locations = new Map();
for (const [key,role] of positions) {
  if (role.pin!==role.schematic) add(locations,role.pin,key);
}
function el(tag, cls, ...children) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  node.append(...children.flat().filter(x => x != null && x !== false));
  return node;
}
function button(cls, action, ...children) {
  const node = el("button",cls,...children);
  node.type = "button";
  node.onclick = action;
  return node;
}
const div = (cls,...args) => el("div",cls,...args);
const small = text => el("span","muted",text);
const mono = text => el("code","",text);
const badge = (text,tone="") => el("span","badge "+tone,text);
const heading = (title,count) => el("h2","",title,count == null ? null : el("span","count",count));
const amount = q => Array.isArray(q) ? q.join(" to ") : q ?? "Unknown";
const money = sums => Object.entries(sums).map(([k,v])=> k+" "+amount(v)).join("  ·  ") || "Unknown";
const countOf = (n,word) => n+" "+word+(n===1?"":"s");
const label = key => positions.get(key)?.title || records.get(key)?.title || key;
const facts = (title,...children) => div("section",el("h3","",title),...children);
const lines = bill?.lines || [];
function fold(title, count, ...children) {
  return el("details","panel fold",el("summary","",heading(title,count)),...children);
}
function chunk(rows,render,size=30) {
  const box=div("rows");
  let offset=0;
  function show() {
    box.querySelector(":scope > .more")?.remove();
    const end=Math.min(offset+size,rows.length);
    for (;offset<end;offset++) box.append(render(rows[offset]));
    if (offset<rows.length) box.append(button("more",show,"Show more ("+(rows.length-offset)+" left)"));
  }
  show();
  return box;
}

const narrow = matchMedia("(max-width: 930px)");
const trail=[];
let focusPin;
function traceLink(pin,text) {
  if (!records.has(pin) && !positions.has(pin)) return mono(text || pin);
  const link=button("link",()=>inspect(pin),text || pin);
  link.title=label(pin);
  link.dataset.pin=pin;
  return link;
}
function entry(pin,subtitle) {
  const node=records.get(pin);
  const link=button("entry",()=>inspect(pin),
    div("entry-text",el("b","",label(pin)),small(subtitle || pin)),
    pending.has(pin) ? badge("Review","warn") : node?.state==="draft" ? badge("Draft","warn") : null,
    el("span","arrow","›"));
  link.dataset.pin=pin;
  return link;
}
function links(title,pins) {
  const keys=[...new Set(pins)];
  return keys.length ? facts(title+" ("+keys.length+")",chunk(keys,p=>entry(p),6)) : null;
}
function walk(seeds,backwards=false) {
  const seen=new Set(), stack=[...seeds];
  while (stack.length) {
    const next=stack.pop();
    if (seen.has(next)) continue;
    seen.add(next);
    for (const edge of (backwards?consumers:inputs).get(next)||[]) stack.push(backwards?edge.from:edge.to);
  }
  return seen;
}
function impact(key) {
  const role=positions.get(key);
  const pins=walk([role?.pin||key],true);
  // A coupled position can be an independent revision. Include its consumers
  // without turning the link into a directed dependency or a cycle.
  const peers=new Set();
  function include(r) {
    for(const ref of r.coupled||[]) {
      const peer=positions.get(r.schematic+":"+ref);
      if(peer && peer.pin!==peer.schematic) peers.add(peer.pin);
    }
  }
  if(role) include(role);
  for(const pin of pins) for(const place of locations.get(pin)||[]) include(positions.get(place));
  for(const p of walk(peers,true)) pins.add(p);
  return pins;
}
function selectedReasons(key) {
  const refs = placements.get(key) || [];
  const upstream=walk(records.has(key)?[key]:[]);
  function include(pin) {
    if (pin && !upstream.has(pin)) for (const id of walk([pin])) upstream.add(id);
  }
  function includeRole(role) {
    if (role.pin !== role.schematic) include(role.pin);
    else include(role.basis);
    if (upstream.has(role.schematic)) return;
    upstream.add(role.schematic);
    for (const e of inputs.get(role.schematic)||[]) {
      if (e.relation==="uses" && records.get(e.to)?.kind!=="position") include(e.to);
    }
  }
  if (positions.has(key)) includeRole(positions.get(key));
  else for (const line of refs) {
    upstream.add(line.source);
    if (line.design) include(line.design);
    else if (line.details) {
      includeRole(line.details);
      for (const e of inputs.get(line.source)||[]) {
        const board=inputs.get(e.to)||[], owner=line.details.schematic;
        if (e.relation==="uses" && records.get(e.to)?.kind==="pcb" && board.some(d=>d.to===owner)) {
          upstream.add(e.to);
          for (const d of board) if (d.to!==owner) include(d.to);
        }
      }
    }
    else if (line.role) for (const e of inputs.get(line.source)||[]) if (e.relation==="uses") include(e.to);
  }
  for(const d of review?.decisions || []) if(upstream.has(d.choice)||upstream.has(d.board)) upstream.add(d.pin);
  return upstream;
}
function evidenceLink(pin,reason) {
  const rejected=reason||pending.has(pin);
  const b=button("result "+(rejected?"bad":"good"),()=>inspect(pin),
    el("span","mark",rejected?"!":"✓"),mono(pin),reason && small(reason));
  b.dataset.pin=pin;
  return b;
}
function note(field,value) {
  if (value==null || value.length===0) return null;
  return div("fact",el("dt","",field),el("dd","",Array.isArray(value)?value.join(" · "):value));
}
function interval(limits,unit) {
  const bound=name=>!(name in limits)?"unbounded":limits[name]??"unresolved";
  return bound("min")+" to "+bound("max")+" "+unit;
}
function roleFacts(key,r) {
  const pins=Object.entries(r.pins||{}).map(([p,net])=>div("pair",small("Pin "+p),mono(net)));
  return div("role",div("metrics",note("Nominal",r.value),note("Tolerance",r.tolerance ?? "Unspecified")),
    r.limits && note("Working limits",interval(r.limits,r.unit)),
    note("Conditions",r.conditions), note("Footprint",r.footprint),pins,
    note("Schematic",traceLink(r.schematic)),r.basis && note("Calculation",traceLink(r.basis)),
    r.coupled?.length>0 && note("Coupled with",div("flex",r.coupled.map(ref=>traceLink(r.schematic+":"+ref,ref)))));
}
function recording(result) {
  return result.recording==="run" ? "Command run · exit "+result.exit : "Attestation · no recorded run";
}
function pinLinks(pins) {
  const box=chunk(pins,p=>traceLink(p),6);
  box.className="flex";
  return box;
}
function reviewQuestion(row) {
  return div("row",div("flex",traceLink(row.pin),badge(row.code)),row.question,
    row.failure && div("flex",traceLink(row.failure),row.test && traceLink(row.test),
      row.other_subject && traceLink(row.other_subject),row.together_in && traceLink(row.together_in)),
    row.previous_targets && note("Earlier targets",pinLinks(row.previous_targets)),
    row.later_pass && note("Later recorded pass",traceLink(row.later_pass)),
    row.subjects && note("Selected subjects",pinLinks(row.subjects)),
    row.named_replacements && note("Named replacements",pinLinks(row.named_replacements)),
    row.removed?.map(q=>small(q)),(row.removed || row.failure) && mono("engtrace "+row.next.join(" ")));
}
function challengeStatus(row) {
  const tone=row.blocking?"bad":row.status==="resolved"?"":"warn";
  if (row.option || row.previous_target) {
    const where=row.option?"Other option":row.previous_selection?"Previous selection":"Previous design";
    const state=row.state==="draft"?"Draft":row.answer?"Answer unassessed":"Unanswered";
    return badge(where+" · "+state,tone);
  }
  return badge(row.status,tone);
}
function objection(row) {
  return div("row",div("flex",challengeStatus(row),traceLink(row.pin),small("on"),traceLink(row.selected||row.option||row.previous_target||row.target)),
    el("b","",row.title),row.reason && small(row.reason));
}
function detailsFor(n) {
  const fields={criterion:"Acceptance",conditions:"Conditions",verification:"Method",method:"Procedure",
    origin:"Origin",reason:"Rationale",goal:"Goal",constraints:"Constraints",reopen:"Revisit when",
    datum:"Datum",envelope:"Envelope",open:"Open questions",sku:"SKU"};
  const detail=el("dl","",Object.entries(fields).map(([k,title])=>note(title,n[k])));
  if(n.replaces) detail.append(note("Replaces",traceLink(n.replaces)));
  if(n.kind==="part") {
    const terms=offers.get(n.pin)||n;
    if(terms.pack!=null || terms.unit_cost!=null) {
      if(!offers.has(n.pin)) detail.append(note("Unit price",unitCost(n)));
      detail.append(note("Pack",terms.pack??1));
    }
    const basis=latestFor.get(n.pin)||n.price_basis;
    if(basis) detail.append(note("Newer offer",traceLink(basis)));
    const stock=records.get(bill?.stock);
    for(const count of stock?.items || []) {
      if(count.item===n.pin || stock.equivalent_counts?.[n.pin]?.includes(count.item))
        detail.append(note("Counted",div("flex",amount(count.qty),small("in"),traceLink(bill.stock),
          count.item!==n.pin && div("flex",small("as"),traceLink(count.item)))));
    }
  }
  if(n.kind==="stock" && n.items) detail.append(note("Counts for this bill and its options",
    n.items.length ? chunk(n.items,i=>div("flex",traceLink(i.item),mono("× "+amount(i.qty))),8) : "No matching items"));
  if (n.kind==="challenge") {
    const rows=check.challenges.filter(c=>c.pin===n.pin);
    for (const row of rows) {
      detail.append(note("Review status",challengeStatus(row)));
      if(row.selected && (rows.length>1 || row.selected!==n.target)) detail.append(note("Current subject",traceLink(row.selected)));
      if(row.applied_support?.length) detail.append(note("Applied here",pinLinks(row.applied_support)));
      if(row.option) detail.append(note("Not selected",traceLink(row.option)),note("Considered in",pinLinks(row.via)));
      if(row.previous_selection) detail.append(note("Earlier configuration",traceLink(row.previous_selection)),
        note("Earlier subject",traceLink(row.previous_target)),note("Review the change","Check whether this question applies to the replacement."),
        note("Earlier context",mono("engtrace "+row.next.join(" "))));
      else if(row.previous_target) detail.append(note("Review the change",
        "A trial links the two designs. Check whether the question still applies. An earlier answer gives the new design no approval."));
      if(row.possible_replacements?.length) detail.append(note("Possible replacements",pinLinks(row.possible_replacements)));
      for(const cause of row.causes) detail.append(note(cause.code,
        div("item",traceLink(cause.pin),cause.message,mono("engtrace "+cause.next.join(" ")))));
    }
    detail.append(note("Question about",traceLink(n.target)));
    if(n.answer) {
      detail.append(note(n.state==="draft"?"Proposed answer":"Answer",n.answer));
      if(n.support.length>1) detail.append(note("Evidence required",n.support_mode==="any"?"Any one result":"All listed results"));
      const applied=new Set(rows.flatMap(r=>r.applied_support||[]));
      if(applied.size) {
        const rest=n.support.filter(p=>!applied.has(p));
        if(rest.length) detail.append(note("Other listed results",pinLinks(rest)));
      } else detail.append(note("Supporting results",pinLinks(n.support)));
    }
    detail.append(note("History",mono("engtrace history "+n.pin)));
  }
  const result=evidence.get(n.pin) || n.evidence;
  if (result) {
    if(result.retests?.length) detail.append(note("Earlier failures",pinLinks(result.retests)));
    const repeat=check.retests.find(r=>r.failure===n.pin);
    if(repeat) detail.append(note("Repeated by",traceLink(repeat.repeat)));
    detail.append(note("Recording",recording(result)),
      note("Test",div("flex",traceLink(result.test),badge(result.mode))),
      note("Procedure",result.method),
      note("Procedure conditions",result.test_conditions),
      note("Subjects",pinLinks(result.subjects)),
      note("Stated inputs",pinLinks(result.targets)));
    if (result.credited_for) detail.append(note("Credited for",result.credited_for.length
      ? pinLinks(result.credited_for) : small("No credit in the current matrix")));
    if (result.subject_designs) {
      const designs=result.subject_designs;
      detail.append(note("Tested designs",designs.length
        ? pinLinks(designs)
        : small("No implementation linked to these subjects")));
    }
    if (review.evidence_details) {
      detail.append(note("Observed",mono(result.observed)),
        note("Reviewed by",result.reviewer || "Unreviewed"));
      if(result.uncertainty) detail.append(note("Uncertainty",result.uncertainty));
      if(result.argv) detail.append(note("Tool",result.tool),note("Command arguments",mono(JSON.stringify(result.argv))));
    } else {
      detail.append(note("Saved details",div("",mono("engtrace show "+n.pin),
        small("Or export with --evidence-details. Check for sensitive text before sharing."))));
    }
  }
  if (n.parameters) {
    detail.append(facts(n.kind==="interface"?"Controlling dimensions":"Numeric limits",Object.entries(n.parameters).map(([key,v])=>
      div("pair",key,mono(v.value+(v.tolerance!=null?" ± "+v.tolerance:"")+" "+v.unit)))));
  }
  if (n.choice) {
    detail.append(note("Selected",traceLink(n.choice)),
      note("Other options",div("flex",n.options.filter(p=>p!==n.choice).map(p=>traceLink(p)))));
  }
  if (n.assessment || ((n.choice || n.critical) && review)) {
    const questions=(n.choice || n.critical) && review ? review.questions : n.assessment;
    for (const field of Object.keys(questions)) {
      detail.append(note(review?.questions[field] || field,n.assessment?.[field] || badge("Unanswered","warn")));
    }
  }
  if (n.board) {
    detail.append(note("Retained board",traceLink(n.board)),note("Previous schematic",traceLink(n.previous)),
      note("Replacement",traceLink(n.replacement)));
    if (n.component_changes) for (const [k,v] of Object.entries(n.component_changes)) {
      const keys=Array.isArray(v)?v:Object.keys(v);
      if (keys.length) detail.append(note("Components "+k,keys));
    }
  }
  const sources=[...(n.sources||[]),n.read?.path,...(n.outputs||[])].filter(Boolean);
  if (sources.length) detail.append(facts("Native files",sources.map(s=>mono(s))));
  return detail;
}

function finding(row,detail=false) {
  const b=div("finding",div("flex",badge(row.code,"bad"),!detail && row.pin && traceLink(row.pin),
    row.challenge && traceLink(row.challenge),row.current && traceLink(row.current),row.ref && traceLink(row.pin+":"+row.ref,row.ref),row.slot && mono(row.slot),
    row.variant && small("Variant "+row.variant)),
    row.path && mono(row.path),div("message",row.message));
  if (Array.isArray(row.limits)) b.append(...row.limits.map(t=>div("sub",t)));
  else if (row.code==="range") b.append(
    small("Tolerance interval "+row.minimum+" to "+row.maximum+" "+row.unit),
    small("Working limits "+interval(row.limits,row.unit)));
  for (const cause of row.causes||[]) {
    b.append(div("flex",small("Caused by "+cause.code),traceLink(cause.pin)));
  }
  for (const x of row.rejected_retests||[]) {
    b.append(div("flex",small("Repeat rejected"),traceLink(x.pin),small(x.reason)));
  }
  if(row.test && !detail) b.append(div("flex",small("Test"),traceLink(row.test)));
  for (const [k,label] of [["observed_subjects","Tested on"],["subjects","subjects"],["targets","targets"],["conflicts","Conflicts with"]]) {
    if(row[k]?.length) b.append(div("flex",small(label),row[k].map(p=>traceLink(p))));
  }
  b.dataset.code=row.code;
  return b;
}
function credits(row,key,shared=false,scope) {
  const missing=row.missing_subjects||[];
  if(missing.includes(key)) return [badge("No coverage for "+key,"bad")];
  // The matrix decides credit. In the detail panel, focus on subjects
  // that include this design, including tests of a containing assembly.
  const relevant=pin=>{
    if(!scope) return true;
    const result=evidence.get(pin);
    return result?.subject_designs.some(p=>scope.has(p)) || result?.subjects.some(p=>scope.has(p));
  };
  const results=row.passes.length ? [
    ...missing.filter(p=>!scope || scope.has(p)).map(pin=>button("result bad",()=>inspect(pin),"Missing · "+pin)),
    ...row.passes.filter(relevant).map(p=>shared && !pending.has(p) ? traceLink(p) : evidenceLink(p)),
  ] : (row.rejected||[]).filter(r=>relevant(r.pin)).map(r=>evidenceLink(r.pin,r.reason));
  if(results.length<missing.length+row.passes.length+(row.rejected?.length||0)) {
    results.push(traceLink(row.requirement,"All subjects"));
  }
  return results.length ? results : [badge("No passing evidence","bad")];
}
function matrixRow(row) {
  return div("matrix-row",
    button("target",()=>inspect(row.requirement),el("b","",row.title),
      div("flex",mono(row.requirement),small(row.verification || "Verification")),
      row.criterion && small(row.criterion)),
    div("credits",credits(row)));
}
function placement(line) {
  return div("placement",div("flex",traceLink(line.item),line.position && traceLink(line.position),badge("× "+amount(line.quantity))),
    div("",line.role || badge("Missing role","warn")),mono(line.path),
    line.design && note("Design",traceLink(line.design)),
    line.alternatives.length>0 && note("Alternatives only",div("flex",line.alternatives.map(p=>traceLink(p)))));
}
function unitCost(row) {
  return row.unit_cost==null ? badge("Unpriced","warn") : mono(row.currency+" "+amount(row.unit_cost));
}
function inspect(key,push=true,open=true) {
  const trace=$("#trace"),sheet=$("#sheet"),r=positions.get(key),n=records.get(key);
  if (!r && !n) {
    trace.replaceChildren(div("blank","Select a record to see its purpose, evidence and impact."));
    return;
  }
  if (push && focusPin && key!==focusPin) trail.push(focusPin);
  focusPin=key;
  const close=button("close",()=>sheet.close(),"×");
  close.setAttribute("aria-label","Close details");
  const kind=r?"position":n.kind;
  const owner=r?.schematic||key;
  const title=el("h2","",label(key));
  title.tabIndex=-1;
  trace.replaceChildren(
    div("trace-head",trail.length ? button("back",()=>inspect(trail.pop(),false),"‹ Back") : el("span","eyebrow","Trace details"),
      div("flex",badge(kind),close)),
    div("record",title,div("flex",mono(key),n && badge(n.state,n.state==="draft"?"warn":""),
      (r?.critical||n?.critical) && badge("Critical","warn"),n?.joint && badge("Joint check"),
      n?.kind==="challenge" ? badge("Review record") : key===bill?.stock ? badge("Stock applied")
        : key===bill?.built?.pin ? badge("Observed build") : !active.has(owner) && badge("Outside selection","warn"),
      pending.has(owner) && badge("Needs review","warn"),
      n?.outcome && badge("Recorded "+n.outcome,n.outcome==="pass"?"":"bad"))));
  const upstream=selectedReasons(key);
  const ownIssues=diagnostics.filter(d=>d.pin===key || (r && (d.pin===owner||d.pin===r.pin) && d.ref===r.ref));
  if (ownIssues.length) trace.append(facts("Findings",chunk(ownIssues,d=>finding(d,true),5)));
  const conflicts=diagnostics.filter(d=>d.code==="conflicting-evidence" &&
    [d.conflicts,d.subjects,d.targets].some(pins=>pins?.includes(key)));
  if (conflicts.length) trace.append(facts("Conflicting evidence",div("flex",conflicts.map(d=>traceLink(d.pin)))));
  const requires=[...upstream].filter(p=>p!==key &&
    ["need","function","quality","constraint","preference","assumption","decision","compatibility"].includes(records.get(p)?.kind));
  const results=check.matrix.filter(row=>upstream.has(row.requirement) || row.passes.includes(key) || row.rejected?.some(x=>x.pin===key));
  const rows=placements.get(key);
  const offer=offers.get(key);
  const affected=impact(key);
  affected.delete(r?.pin||key);
  const direct=[...new Set((consumers.get(r?.pin||key)||[]).map(e=>e.from))];
  const further=[...affected].filter(p=>!direct.includes(p));
  const sourcePins=r ? [r.pin!==owner?r.pin:r.basis,owner].filter(Boolean) : (inputs.get(key)||[]).map(e=>e.to);
  const omitted=[...(review?.omissions||[]),...(review?.native_omissions||[])].find(x=>x.position===key);
  const positionsHere=kind==="schematic" ? [...positions].filter(([,v])=>v.schematic===key).map(([p])=>p) : locations.get(key)||[];
  function section(content) { if(content) trace.append(content); }
  const concerns=check.challenges.filter(c=>c.pin!==key && (upstream.has(c.selected||c.option||c.previous_target||c.target)
    || c.previous_selection===key || c.possible_replacements?.includes(key) || c.support?.includes(key) || c.via?.includes(key)
    || affected.has(c.selected||c.option||c.previous_target||c.target)));
  if(concerns.length) section(facts("Review challenges",chunk(concerns,objection,4)));
  const prompts=check.prompts.filter(p=>p.pin===key || p.targets?.includes(key) ||
    p.subjects?.includes(key) || p.previous_targets?.includes(key));
  if(prompts.length) section(facts("Questions for review",chunk(prompts,reviewQuestion,4)));
  const draft=check.pending_questions.find(q=>q.selected===key);
  if(draft) section(facts("Draft questions",traceLink(draft.pin),draft.open.map(q=>div("sub",q))));
  if (omitted) section(div("hint",omission(omitted)));
  section(r ? roleFacts(key,r) : detailsFor(n));
  if(offer) section(div("metrics",note("Installed",amount(offer.installed)),note("Unit price",unitCost(offer))));
  const shared=kind==="part" && rows?.some(line=>line.role && !line.position && !line.design);
  const designs=kind==="part" && !shared ? (rows||[]).map(l=>l.design||l.details?.schematic).filter(Boolean)
    : kind==="position" && !r ? positionsHere.map(p=>positions.get(p).schematic)
    : ["position","interface","mechanical","software","schematic","pcb"].includes(kind) ? [owner] : [];
  const scope=kind==="interface" ? walk(designs,true) : designs.length ? new Set(designs) : null;
  if (rows) section(facts("Placements",chunk(rows,placement,4)));
  if (alternateFor.has(key)) section(facts("Alternative for",chunk(alternateFor.get(key),line=>
    div("placement",div("flex",traceLink(line.item),line.position && traceLink(line.position)),line.role,mono(line.path)),4)));
  if (shared) section(div("hint","A role without a design or position inherits the assembly purpose. These results do not establish a test of the part."));
  if (kind!=="configuration" && kind!=="bom") section(links(shared?"Assembly purpose and decisions":"Purpose and decisions",requires));
  if (results.length) section(facts(shared?"Assembly evidence":"Evidence by requirement",chunk(results,row=>
    div("credit-row",traceLink(row.requirement,row.title),div("flex",credits(row,owner,shared,row.requirement===key ? null : scope))),5)));
  section(links("Positions",positionsHere));
  section(links("Direct inputs",sourcePins));
  section(links("Used by",direct));
  section(links("Further impact",further));
  if(open) {
    placeTrace();
    if(narrow.matches && !sheet.open) sheet.showModal();
    if(!narrow.matches && trace.getBoundingClientRect().top>innerHeight-100) trace.scrollIntoView();
    title.focus({preventScroll:true});
  }
  trace.scrollTop=0;
  sheet.scrollTop=0;
}
function placeTrace() {
  const trace=$("#trace"),dest=$(narrow.matches?"#sheet":"#dock");
  if (trace.parentElement===dest) return;
  if (!narrow.matches) $("#sheet").close();
  dest.append(trace);
}
// A newly attached frame may get its full width only after the script runs.
narrow.addEventListener("change",placeTrace);
window.addEventListener("load",placeTrace);
placeTrace();

function omission(o) {
  const reason=o.reason || [o.dnp && "Do not populate",o.exclude_from_bom && "Excluded by source"].filter(Boolean).join(" · ");
  const owner=o.position?.split(":")[0];
  return div("row",div("flex",traceLink(o.position||o.design),o.critical && badge("Critical","warn"),
    o.variants && small(o.variants.join(", "))),o.role && el("b","",o.role),small(reason),
    o.critical && div("flex",small("Check whether the evidence still applies."),
      o.basis && traceLink(o.basis),
      o.coupled?.map(ref=>traceLink(owner+":"+ref,ref))));
}
function decision(d) {
  return div("row",div("flex",traceLink(d.pin,d.title),badge(d.state,d.state==="draft"?"warn":"")),
    d.choice ? div("flex",small("Selected"),traceLink(d.choice),d.options.filter(p=>p!==d.choice).map(p=>div("flex",small("Alternative"),traceLink(p)))) :
      div("flex",small("Retain"),traceLink(d.board),small("with"),traceLink(d.replacement)),
    small(d.reason));
}
function panel(title,count,...rows) {
  return div("panel",heading(title,count),...rows);
}
function blockerList(rows) {
  // Retain every diagnostic. Bring direct causes ahead of repeated consequences.
  const groups=new Map();
  const labels=new Map([
    ["draft","Draft revisions"],["incomplete","Incomplete records"],["open","Open limits"],
    ["untested-design","Untested designs"],["unverified","Unverified requirements"]
  ]);
  for (const code of labels.keys()) {
    if (rows.filter(r=>r.code===code).length<=3) labels.delete(code);
  }
  for (const row of rows) {
    const key=labels.get(row.code) || (row.code==="outdated" ? row.input+" → "+row.current :
      ["unknown-position","missing-line","untraced-position","duplicate-position"].includes(row.code) ?
        row.code+" · "+row.pin : row);
    add(groups,key,row);
  }
  const priority=([,list])=>({changed:0,missing:0,"empty-source":0,stale:1,open:2,outdated:3,draft:5})[list[0].code]??4;
  const ordered=[...groups].sort((a,b)=>priority(a)-priority(b));
  return panel("Blockers",rows.length,chunk(ordered,([label,items])=>{
    if (items.length===1) return finding(items[0]);
    return el("details","group",el("summary","row",badge(items.length+" findings","bad"),label),chunk(items,row=>finding(row)));
  },8));
}
function showReview() {
  const root=$("#review");
  const blockers=diagnostics.filter(d=>d.code!=="uncovered");
  const gaps=diagnostics.filter(d=>d.code==="uncovered");
  function list(title,rows,render,expand=false) {
    if(rows?.length) root.append((expand?panel:fold)(title,rows.length,chunk(rows,render,8)));
  }
  const link=x=>entry(x.pin);
  const path=p=>div("row",mono(p));
  if (blockers.length) root.append(blockerList(blockers));
  list("Review challenges",check.challenges,objection,true);
  list("Separate roles",roleQuestions,reviewQuestion,true);
  list("Earlier trials with removed targets",earlierTrials,reviewQuestion,true);
  list("Questions for review",check.prompts.filter(q=>q.code!=="separate-roles" && q.code!=="removed-target"),reviewQuestion);
  list("Draft questions",check.pending_questions,q=>div("row",div("flex",traceLink(q.pin),small("Draft after"),traceLink(q.selected)),q.open.map(t=>small(t))));
  list("Files without an owner",gaps,d=>path(d.path),!blockers.length);
  list("Affected records",check.needs_review,p=>entry(p));
  list("Deferred legacy files",check.deferred,path,true);
  list("Changes outside this selection",check.other_edits,d=>div("row",traceLink(d.pin),mono(d.path)));
  list("Export reminders",check.export_reviews,r=>div("row",div("flex",traceLink(r.pin),mono(r.path)),small(r.message)),true);
  if(configuration) {
    list("Critical omissions",check.critical_omissions,omission,true);
    list("Verification",check.matrix,matrixRow,true);
    if (!check.matrix.length) root.append(div("hint","This selection has no verification rows."));
    list("Recorded results",review.evidence,r=>entry(r.pin,r.pin+" · "+r.outcome+" · "+recording(r)));
    list("Decisions",review.decisions,decision,true);
    list("Requirements and assumptions",review.requirements,link);
    list("Design objectives",review.objectives,link);
    list("Unallocated requirements",review.unallocated,link);
    list("Excluded requirements",Object.entries(review.exclude),([pin,reason])=>div("row",traceLink(pin),small(reason)));
    list("Omitted from the bill",review.omissions.filter(o=>!o.critical),omission);
    list("Native exclusions",review.native_omissions,omission);
  } else {
    root.append(div("hint","This view checks the working register. Export a configuration to see its verification matrix, decisions and bill."));
    list("Assumptions",check.assumptions,link);
    list("Draft records",check.drafts,p=>entry(p));
  }
  list("Repeated checks",check.retests,r=>div("row",div("flex",small("Failure"),traceLink(r.failure),small("Repeat"),traceLink(r.repeat))));
  list("Clarifications",check.clarifications,r=>div("row",div("flex",traceLink(r.base),mono(r.pin)),
    el("b","",r.title),small(r.reason),r.reviewer && small("Reviewed by "+r.reviewer)));
  list("All records in scope",check.pins,p=>entry(p),!configuration);
}

function assembly() {
  const groups=new Map(), buckets=new Map();
  for (const [path,branch] of Object.entries(branches)) groups.set(path,{...branch,path});
  for (const item of [...groups.values(),...lines]) {
    let path=item.path;
    do { path=path.slice(0,Math.max(0,path.lastIndexOf("/"))); } while(path && !groups.has(path));
    add(buckets,path,item);
  }
  function leaf(l) {
    const price=offers.get(l.item);
    return div("leaf",
      div("item",div("flex",l.position && traceLink(l.position,l.details?.ref),traceLink(l.item,l.sku || l.item)),
        l.role || badge("Missing role","warn"),mono(l.path),
        l.alternatives.length>0 && div("flex",small("Alternatives only"),l.alternatives.map(p=>traceLink(p)))),
      div("qty",el("b","","× "+amount(l.quantity)),div("flex",unitCost(price),small("each"))));
  }
  function children(path,depth=0) {
    const rows=buckets.get(path)||[];
    return chunk(rows,row=>{
      if(!row.pin) return leaf(row);
      const group=el("details","branch",
        el("summary","",div("item",el("b","",label(row.pin)),mono(row.path),
          small(amount(row.each)+" per parent · "+row.pin)),
          div("qty",el("b","","× "+amount(row.quantity)),mono(money(row.installed_cost)),
            row.unpriced.length>0 && badge("Partial","warn"))));
      function expand() {
        if (group.open && group.childElementCount===1) {
          group.append(div(depth<3?"children":"",children(row.path,depth+1)));
        }
      }
      group.ontoggle=expand;
      if(lines.length<=100 && depth<3) { group.open=true; expand(); }
      return group;
    });
  }
  const input=el("input");
  input.type="search";
  input.placeholder="Filter by path, part, role or position";
  input.setAttribute("aria-label","Filter assembly");
  const tree=children("");
  const filtered=div("");
  input.oninput=()=>{
    const query=input.value.trim().toLowerCase();
    tree.hidden=!!query;
    if (!query) { filtered.replaceChildren(); return; }
    const matches=lines.filter(x=>[x.path,x.item,x.sku,x.role,x.position].join(" ").toLowerCase().includes(query));
    filtered.replaceChildren(div("row",small(countOf(matches.length,"matching path")+". Totals include all paths.")),chunk(matches,leaf));
  };
  return div("",lines.length>10 && div("filter",input),tree,filtered);
}
function purchasing() {
  function order(prices) {
    return chunk(prices.totals,o=>div("buy",
      div("item",div("flex",traceLink(o.price_basis||o.item,o.sku || o.item),mono(o.price_basis||o.item)),
        o.price_basis && (o.design_items || o.price_basis!==o.item) &&
          div("flex",small("For"),pinLinks(o.design_items||[o.item])),small(o.origin)),
      div("counts",note("Installed",amount(o.installed)), note("On hand",o.stock_assumed?"0 assumed":o.on_hand==null?"Unknown":amount(o.on_hand)),note("Pack",o.pack),
        note("To buy",el("b","",amount(o.to_buy))),note("Per unit",unitCost(o)))));
  }
  const latest=report.repriced;
  const result=div("",div("row",el("b","","Pinned offers"),small("Order packs apply to the whole selection.")),order(bill));
  if(latest?.error) result.append(div("hint","Current prices unavailable. ",latest.error.message));
  else if(latest) result.append(div("row",div("flex",el("b","","Latest reviewed offers"),
    latest.estimated && badge("Estimate","warn")),small("Same selection and stock. The pinned order stays unchanged."),
    div("flex",small("Cost to buy"),el("b","",money(latest.purchase_cost))),
    latest.unpriced.length>0 && div("flex",badge("Partial","warn"),small("Missing prices"),pinLinks(latest.unpriced))),order(latest));
  return result;
}
function observed() {
  const b=bill.built;
  const diffs=new Map(b.deviations.map(x=>[x.path,x]));
  return div("",div("row",div("flex",traceLink(b.pin),
    b.state==="draft" && badge("Draft","warn"),small("Serial "+b.serial),
    badge(countOf(b.deviations.length,"deviation"),diffs.size?"warn":""),
    b.extra.length>0 && badge(b.extra.length+" extra","warn"),
    badge(b.unrecorded.length+" unrecorded",b.unrecorded.length?"warn":"")),small(b.origin)),
    chunk(b.items,x=>{
      const dev=diffs.get(x.path);
      return div("row",div("flex",mono(x.path),b.extra.includes(x.path) && badge("Extra","warn")),
        div("flex",traceLink(x.item),el("b","","× "+x.qty),x.lot && small("Lot "+x.lot)),
        dev && div("flex",badge("Deviation","warn"),small("Planned"),traceLink(dev.planned_item),small("× "+amount(dev.planned_qty))));
    }),b.unrecorded.length>0 && facts("Unrecorded paths",chunk(b.unrecorded,p=>div("row",mono(p)))));
}
function showBOM() {
  const root=$("#bom");
  if(!bill) {
    const message=report.bill_error?.message || (configuration?"No bill is selected for this configuration.":"Export a configuration to see its bill.");
    root.append(panel("Bill of materials",null,div("blank",message)));
    return;
  }
  const price=(title,sums)=>div("total",small(title),el("strong","",Object.keys(sums).length ? Object.entries(sums).map(([k,v])=>div("",k+" "+amount(v))) : "Unknown"));
  const stock=records.get(bill.stock);
  root.append(div("panel",
    div("bill-head",heading("Bill of materials"),div("flex",traceLink(bill.bom),bill.estimated && badge("Estimate","warn"))),
    div("prices",price("Installed cost",bill.installed_cost),price("Cost to buy",bill.purchase_cost)),
    div("row",stock ? div("flex",small("On hand from"),traceLink(bill.stock),
      bill.stock_state==="draft" && badge("Draft","warn"),el("b","",stock.title)) : small("No stock applied."),
      bill.stock_origin,report.repriced && small("Totals use pinned prices. See Purchase for the current comparison.")),
    bill.unpriced.length>0 && div("hint",el("b","","Partial costs. Missing prices for "+countOf(bill.unpriced.length,"item")+"."),
      div("flex",bill.unpriced.slice(0,8).map(p=>traceLink(p)),bill.unpriced.length>8 && small("See Purchase for all items.")))));
  const picker=div("switch"),body=div("");
  function option(name,count,make) {
    let content;
    const b=button("",()=>{
      for(const sibling of picker.children) sibling.setAttribute("aria-pressed",String(sibling===b));
      content??=make();
      body.replaceChildren(content);
    },name,el("span","count",count));
    picker.append(b);
    return b;
  }
  option("Assembly",lines.length,assembly);
  option("Purchase",bill.totals.length,purchasing);
  if(bill.built) option("As built",bill.built.items.length,observed).id="as-built-tab";
  picker.firstChild.click();
  root.append(div("panel",picker,body));
}
function showActivity() {
  const root=$("#activity");
  if(!activity) {
    root.append(panel("Local activity",null,div("blank","This snapshot omits recent activity. Include it with ",
      mono("--activity"),". ",button("link",()=>$("#refresh").click(),"Refresh instructions"))));
    return;
  }
  const tone=key=>({open:"bad",resolved:"good",pass:"good",fail:"bad"})[key]||"warn";
  root.append(div("hint","Across this checkout · Recording "+activity.recording+" · "+activity.matched+" retained attempts.",
    activity.invalid>0 && div("",activity.invalid+" unreadable entries."),
    div("","Status follows comparable attempts in local history. Use Review for this selection.")));
  if(activity.issues.length) root.append(panel("Recorded issues",activity.issues.length,
    chunk(activity.issues,i=>div("issue",mono(i.code),small("× "+i.count),badge(i.status,tone(i.status))))));
  const recent=[...activity.events].reverse();
  root.append(panel("Recent checks",recent.length,
    recent.length ? chunk(recent,r=>div("run",
      div("flex",el("b","",r.operation),small(r.time ? new Date(r.time).toISOString().slice(0,19).replace("T"," ")+" UTC" : "Time unavailable"),
        r.duration_ms!=null && small(r.duration_ms+" ms"),badge(r.outcome,tone(r.outcome))),
      r.codes.length>0 && mono(r.codes.join(", ")))) :
      div("blank","No local checks were available when this report was generated.")));
}

const tabs={review:showReview,bom:showBOM,activity:showActivity};
function navigate(view) {
  for(const [name,render] of Object.entries(tabs)) {
    const link=$("#"+name+"-tab"),root=$("#"+name);
    root.hidden=name!==view;
    link.removeAttribute("aria-current");
    if (name===view) {
      link.setAttribute("aria-current","page");
      if(!root.childElementCount) render();
    }
  }
}
for(const name in tabs) $("#"+name+"-tab").onclick=()=>navigate(name);

const query=$("#query"), search=$("#search");
function matches() {
  const q=query.value.trim().toLowerCase();
  const perfect=[],nets=[],partial=[];
  for(const [key,n] of [...records,...positions]) {
    const names=[key,n.sku,n.ref,n.ref && key.replace(/@\d+:/,":")].filter(Boolean).map(s=>s.toLowerCase());
    if(names.includes(q)) perfect.push(key);
    else if(q && Object.values(n.pins||{}).some(net=>net.toLowerCase()===q)) nets.push(key);
    else if(!q || [...names,n.title,n.kind,n.read?.path,...(n.sources||[]),...(n.outputs||[]),
      ...Object.values(n.pins||{})].join(" ").toLowerCase().includes(q)) partial.push(key);
  }
  const found=[...perfect,...nets,...partial];
  const box=chunk(found,p=>{
    const net=q && Object.values(positions.get(p)?.pins||{}).find(net=>net.toLowerCase()===q);
    const row=entry(p,net && p+" · "+net);
    row.onclick=()=>{ search.close(); inspect(p); };
    return row;
  },20);
  $("#matches").replaceChildren(found.length?box:div("blank","No matching record or position."));
  $("#matches").scrollTop=0;
}
$("#find").onclick=()=>{
  query.value="";
  matches();
  search.showModal();
  query.focus();
};
query.oninput=matches;
query.onkeydown=e=>{if(e.key==="Enter") $("#matches .entry")?.click();};
document.addEventListener("keydown",event=>{
  if(event.key==="/" && !event.target.matches?.("input") && !event.metaKey && !event.ctrlKey && !$("dialog[open]")) {
    event.preventDefault();
    $("#find").click();
  }
});
for(const dialog of document.querySelectorAll("dialog")) {
  const close=dialog.querySelector(".close");
  if(close) close.onclick=()=>dialog.close();
}

const snapshot=document.body.dataset.snapshot;
const refresh=["engtrace report",configuration,check.base && "--base "+check.base,
  check.mode==="incremental" && "--incremental",bill?.stock && "--stock "+bill.stock,
  bill?.built && "--built "+bill.built.pin,activity && "--activity",review?.evidence_details && "--evidence-details",
  "--output report.html"];
$("#stamp").textContent=snapshot.slice(0,10);
$("#digest").textContent=snapshot;
$("#command").textContent=refresh.filter(Boolean).join(" ");
$("#refresh-note").textContent=(configuration?"The command keeps the exact revision. Use the ID without @revision for the latest selection. ":"")+
  (activity?"Activity includes local outcomes and issue codes.":"Add --activity for recent local outcomes and issue codes.")+
  (review?.evidence_details?" This file can contain command arguments, observations and reviewer names.":"");
$("#refresh").onclick=()=>$("#help").showModal();

const pass=!diagnostics.length;
const roleQuestions=check.prompts.filter(q=>q.code==="separate-roles");
const earlierTrials=check.prompts.filter(q=>q.code==="removed-target");
const deferred=check.deferred?.length||0;
const title=selected?.title || "Working register";
document.title=title+" · "+report.project+" · Engineering Trace";
$("#project").textContent=report.project;
$("#scope").textContent=configuration?"Configuration":check.mode==="incremental"?"Incremental coverage":"Working coverage";
$("h1").textContent=title;
const caption=$("#subtitle");
if(selected) caption.append(mono(configuration),badge(selected.state,selected.state==="draft"?"warn":""));
if(selected?.variant) caption.append(small("Variant "+selected.variant));
if(check.base) caption.append(mono("Base "+check.base.slice(0,10)));
caption.append(small(countOf(check.pins.length,"record")));
const status=pass?(deferred?"Legacy gaps deferred":configuration?"Trace check passed":"Working check passed"):"Review required";
const tone=pass?(deferred?"warn":"good"):"bad";
$("#verdict").append(div("status "+tone,el("span","mark",pass&&!deferred?"✓":"!"),status),
  small(countOf(diagnostics.length,"finding")+" · "+pending.size+" affected"+(deferred?" · "+deferred+" deferred":"")));
for(const [rows,label] of [[earlierTrials,"earlier trial"],[roleQuestions,"separate role"]]) {
  if(!rows.length) continue;
  $("#verdict").append(button("badge warn",()=>{
    navigate("review");
    inspect(rows[0].pin);
  },countOf(rows.length,label)+" to review ›"));
}
if(bill?.stock_state==="draft") {
  $("#verdict").append(button("badge warn",()=>navigate("bom"),"Draft stock · "+bill.stock+" ›"));
}
if(bill?.built) {
  const {deviations,extra,unrecorded}=bill.built;
  const draft=bill.built.state==="draft";
  const gaps=[draft?"Draft build":"As built"];
  if(deviations.length) gaps.push(countOf(deviations.length,"deviation"));
  if(extra.length) gaps.push(extra.length+" extra");
  if(unrecorded.length) gaps.push(unrecorded.length+" unrecorded");
  if(draft || gaps.length>1) $("#verdict").append(button("badge warn",()=>{
    navigate("bom");
    $("#as-built-tab").click();
    $("#as-built-tab").focus();
  },gaps.join(" · ")+" ›"));
}
$("#version").textContent="engtrace "+report.version;
navigate("review");
const firstBlocker=$("#review .finding [data-pin]")?.dataset.pin;
inspect(firstBlocker || check.matrix[0]?.requirement || configuration || check.pins[0],false,false);
