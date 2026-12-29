# Engineering Trace

Engineering Trace is a project in development for engineers who work with coding agents on physical products. Its goal is to make two questions easy to answer from the files in a project.

- Why does this part or design decision exist?
- If it changes, which designs, calculations, purchases and tests need review?

## Intended workflow

Start with a need and an acceptance check. Compare proposed solutions before choosing one. Keep each schematic, board, mechanical model and assembly on its own revision. Record the exact inputs that each decision used.

For example, a schematic revision can change the range of acceptable values for a resistor. The engineer needs to know which boards use that schematic, which component positions share the constraint and whether the existing boards still work. A compatibility review can preserve a board revision and explain why it remains valid.

The same principle applies to mechanical interfaces. When a mounting pattern changes, both sides of the interface need a fit check. A new drawing alone does not establish that the parts fit.

## Goals for the first usable release

- Work alongside existing design files. Keep each fact in one place.
- Give agents structured queries and actions so they can explain the design, draw a dependency graph or prepare a bill of materials on demand.
- Detect changes to controlled files, including edits made outside the tool. Report missing links and outdated evidence.
- Allow exploratory work. Apply explicit checks before a change becomes part of an accepted design or release.
- Let a new checkout reproduce the decisions, selected revisions and outstanding checks.

This repository currently contains the project brief. Installation and usage instructions will follow the working implementation.
