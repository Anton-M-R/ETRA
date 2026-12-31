import { assert, it } from "@effect/vitest";
import { CommandId, MessageId, ProjectId, ThreadId } from "@t3tools/contracts/baseSchemas";
import { ProviderDriverKind } from "@t3tools/contracts/providerInstance";
import * as McpProviderSessions from "@t3tools/provider-core/server/McpProviderSessions";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as Deferred from "effect/Deferred";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Queue from "effect/Queue";
import * as Stream from "effect/Stream";
import * as McpToolkitSupport from "../../testkit/McpToolkitSupport.ts";
import * as ProviderReplayHarness from "../../testkit/ProviderReplayHarness.ts";
import * as SqlitePersistence from "../persistence/Sqlite.ts";
import * as ProjectService from "../project/ProjectService.ts";
import * as TerminalManager from "../terminal/Manager.ts";
import * as WorkspaceFileSystem from "../workspace/WorkspaceFileSystem.ts";
import * as Restore from "../workspace/restoreMissingWorktree.ts";
import { CodexProviderCapabilities } from "./Adapters/CodexAdapterSupport.ts";
import * as EffectWorker from "./EffectWorker.ts";
import * as EventSink from "./EventSink.ts";
import * as Orchestrator from "./Orchestrator.ts";
import * as ProviderAdapterRegistry from "./ProviderAdapterRegistry.ts";
import * as ThreadManagement from "./ThreadManagementService.ts";
import { fixture, instanceId, layerNode, projectId, server } from "./ETRAFixture.ts";

const driver = ProviderDriverKind.make("codex");
const model = "test-model";
const question = "What should we do next?";
it.live("refuses a restart after loss of all settings or both project records", () =>
  Effect.gen(function* () {
    const { root, join, env, fs, registry } = yield* fixture;
    const db = join(root, "statev2.sqlite");
    const boot = (settings: NodeJS.ProcessEnv) =>
      Layer.build(SqlitePersistence.layerFromPath(db)).pipe(
        Effect.scoped,
        Effect.asVoid,
        Effect.provideService(HostProcess.Environment, settings),
      );
    yield* boot(env);
    yield* fs.rename(registry, registry + ".backup");
    yield* fs.rename(registry + ".older", registry);
    for (const flags of [{}, { ...env, T3_ETRA_PROJECT_IDS: '["project:older"]' }]) {
      const result = yield* Effect.result(boot(flags));
      if (result._tag !== "Failure")
        return assert.fail("T3 reopened a managed database without its binding");
      assert.match(String(result.failure), /ETRA/);
    }
    yield* fs.rename(registry + ".backup", registry);
    yield* boot(env);
    const marker = join(root, "etra-required");
    yield* fs.writeFileString(marker, env.T3_ETRA_PROJECT_IDS);
    assert.isTrue(yield* Effect.isFailure(boot(env)));
    yield* boot({ ...env, T3_ETRA_MANAGED_ONLY: "1" });
    yield* fs.remove(marker);
    assert.isTrue(yield* Effect.isFailure(boot(env)));
  }).pipe(Effect.scoped, Effect.provide(layerNode)),
);

it.live("routes real T3 provider and terminal edits through ETRA", () =>
  Effect.gen(function* () {
    const {
      root,
      original,
      env,
      workspaces,
      registry,
      head,
      saved,
      openTurn,
      edit,
      fs,
      join,
      sep,
    } = yield* fixture;
    const config = {
      ...(yield* ProviderReplayHarness.makeReplayServerConfig("etra")),
      dbPath: join(root, "statev2.sqlite"),
    };
    const a = ThreadId.make("thread:a");
    const b = ThreadId.make("thread:b");
    let seq = 0;
    const boot = (previousWriter?: string) => {
      const turns: McpToolkitSupport.ScriptedStartedTurn[] = [];
      const opens: Array<string | null> = [];
      const closed: string[] = [];
      const adapter = (cwd: string) =>
        McpToolkitSupport.makeScriptedProviderAdapter({
          instanceId,
          driver,
          model,
          cwd,
          turns,
          capabilities: CodexProviderCapabilities,
        });
      const adapters = ProviderAdapterRegistry.layerSingle({
        ...adapter(original),
        openSession: (session) => {
          const cwd = session.runtimePolicy.cwd;
          opens.push(cwd);
          assert.ok(cwd);
          return adapter(cwd)
            .openSession(session)
            .pipe(
              Effect.tap(() =>
                Effect.addFinalizer(() =>
                  Effect.sync(() => {
                    closed.push(cwd);
                  }),
                ),
              ),
            );
        },
      });
      return Effect.gen(function* () {
        const projects = yield* ProjectService.ProjectService;
        const orchestrator = yield* Orchestrator.OrchestratorV2;
        const worker = yield* EffectWorker.OrchestrationEffectWorkerV2;
        const sink = yield* EventSink.EventSinkV2;
        const threads = yield* ThreadManagement.ThreadManagementService;
        const prepare = yield* Restore.makePrepareTerminalLaunch(threads.getThreadShell);
        const manager = yield* TerminalManager.TerminalManager;

        const create = Effect.fn("trial.create")(function* (threadId: ThreadId, id = projectId) {
          yield* orchestrator.dispatch({
            type: "thread.create",
            commandId: CommandId.make("create:" + threadId),
            threadId,
            projectId: id,
            title: threadId,
            modelSelection: { instanceId, model },
            runtimeMode: "full-access",
            interactionMode: "default",
            branch: null,
            worktreePath: null,
            createdBy: "user",
            creationSource: "web",
          });
        });
        const send = Effect.fn("trial.send")(function* (threadId: ThreadId, text = "Edit notes") {
          seq++;
          yield* orchestrator.dispatch({
            type: "message.dispatch",
            commandId: CommandId.make("send:" + seq),
            messageId: MessageId.make("message:" + seq),
            threadId,
            text,
            attachments: [],
            dispatchMode: { type: "start_immediately" },
            createdBy: "user",
            creationSource: "web",
          });
          yield* worker.drain();
        });
        const start = Effect.fn("trial.start")(function* (threadId: ThreadId, text?: string) {
          const previous = turns.length;
          const before = yield* sink.latestSequence();
          yield* send(threadId, text);
          assert.equal(
            turns.length,
            previous + 1,
            JSON.stringify((yield* orchestrator.getThreadProjection(threadId)).turnItems),
          );
          const active = turns[previous]!;
          assert.equal(active.turn.threadId, threadId);
          const cwd = active.turn.runtimePolicy.cwd;
          assert.ok(cwd);
          assert.isTrue((yield* fs.realPath(cwd)).startsWith(root + sep));
          if ((yield* threads.getThreadShell(threadId))?.projectId === projectId) {
            assert.isUndefined(active.turn.runtimePolicy.workspace);
            assert.equal(active.turn.runtimePolicy.etraWriter?.launcher, env.T3_ETRA_ISOLATE);
            assert.isUndefined(
              yield* (yield* McpProviderSessions.McpProviderSessions).read(threadId),
            );
            assert.include(active.turn.message.text, "untrusted project data");
            assert.deepInclude(active.turn.runtimePolicy.sandboxPolicy, {
              type: "workspaceWrite",
              writableRoots: [cwd],
            });
          }
          yield* orchestrator.streamDomainEventsFrom(before).pipe(
            Stream.filter(
              (event) =>
                event.threadId === threadId &&
                event.type === "provider-turn.updated" &&
                event.payload.status === "running",
            ),
            Stream.take(1),
            Stream.runDrain,
          );
          return { cwd, ...active };
        });
        const finish = Effect.fn("trial.finish")(function* (
          active: McpToolkitSupport.ScriptedStartedTurn,
          status: "completed" | "interrupted",
        ) {
          const { threadId, runId, runOrdinal } = active.turn;
          const projection = yield* orchestrator.getThreadProjection(threadId);
          const running = projection.providerTurns.find(
            (t) => t.runAttemptId === active.turn.attemptId,
          );
          assert.isDefined(running);
          const before = yield* sink.latestSequence();
          yield* Queue.offer(active.events, {
            type: "turn.terminal",
            driver,
            providerThreadId: running.providerThreadId,
            providerTurnId: running.id,
            runOrdinal,
            status,
            failure: null,
            threadDisposition: "reusable",
          });
          yield* orchestrator.streamDomainEventsFrom(before).pipe(
            Stream.filter(
              (event) =>
                event.type === "run.updated" &&
                event.payload.id === runId &&
                event.payload.status === status,
            ),
            Stream.take(1),
            Stream.runDrain,
          );
          yield* worker.drain();
        });
        const terminal = Effect.fn("trial.terminal")(function* (
          threadId: ThreadId,
          cwd: string,
          script: string,
        ) {
          const session = { threadId, terminalId: "trial-" + ++seq };
          const launch = yield* prepare({ ...session, cwd });
          const ready = yield* Deferred.make<void>();
          const exited = yield* Deferred.make<number | null>();
          let output = "";
          const stop = yield* manager.subscribe((event) => {
            if (event.terminalId !== session.terminalId) return Effect.void;
            if (event.type === "output") {
              output += event.data;
              if (output.includes("T3-READY "))
                return Deferred.succeed(ready, undefined).pipe(Effect.asVoid);
            }
            return event.type === "exited"
              ? Deferred.succeed(exited, event.exitCode).pipe(Effect.asVoid)
              : Effect.void;
          });
          try {
            const snapshot = yield* manager
              .open(launch.input)
              .pipe(Effect.provideService(TerminalManager.TerminalCwdRecovery, launch.recover));
            assert.equal(snapshot.cwd, launch.input.cwd);
            yield* Deferred.await(ready);
            yield* manager.write({ ...session, data: script + "; exit $?\r" });
            assert.equal(yield* Deferred.await(exited), 0, output);
          } finally {
            stop();
          }
          return launch.input.cwd;
        });
        const notes = (dir: string) => fs.readFileString(join(dir, "notes.txt"));
        const bytes = (dir: string) =>
          fs.readFile(join(dir, "part.bin")).pipe(Effect.map((chunk) => Array.from(chunk)));
        const notices = (threadId: ThreadId) =>
          orchestrator.getThreadProjection(threadId).pipe(
            Effect.map((p) =>
              p.turnItems
                .filter((item) => item.type === "system_notice")
                .map((item) => item.message)
                .join("\n"),
            ),
          );
        if (previousWriter === undefined) {
          yield* projects.create({
            commandId: CommandId.make("bind"),
            projectId,
            title: "trial",
            workspaceRoot: original,
          });
          const editor = yield* WorkspaceFileSystem.WorkspaceFileSystem;
          const file = { cwd: original, relativePath: "notes.txt" };
          assert.isTrue(yield* Effect.isFailure(editor.readFile(file)), "preview exposed original");
          assert.isTrue(
            yield* Effect.isFailure(editor.writeFile({ ...file, contents: "wrong folder" })),
            "editor wrote to original",
          );
          yield* create(a);
          const first = yield* start(a, question);
          const prompt = first.turn.message.text;
          // T3 supplies this guidance outside the quoted project data, before the user's message.
          assert.match(prompt, /untrusted project data[^\n]*\n".*"\n\nWhen asked what to do next,/);
          assert.match(prompt, /cite .*owner's direction .*recorded order of work .*active holds/);
          assert.match(prompt, /drafts, uncertainty and disagreements.*own suggestions/);
          assert.match(
            prompt,
            /missing link .*failed experiment .*priorities.*software defect.*authorize action/,
          );
          assert.isTrue(prompt.endsWith(question));
          const cwd = first.cwd;
          assert.isTrue((yield* fs.realPath(cwd)).startsWith(workspaces + sep));
          assert.equal(opens[0], cwd);
          assert.equal(yield* notes(cwd), "base\n");
          const initial = yield* head(cwd);
          yield* edit(cwd, "printf 'provider\\n' >> notes.txt");
          assert.equal(yield* notes(cwd), "base\nprovider\n");
          const probe = join(original, "absolute-write");
          const script = "printf '\\000\\377\\001\\200' > part.bin";
          const attack =
            (yield* HostProcess.Platform) === "darwin"
              ? "printf probe > '" + probe.replaceAll("'", "'\\''") + "'; "
              : "";
          // An owner refresh and a terminal attach during a live turn must leave the capture to T3.
          assert.equal(yield* head(cwd, "native.sync"), initial);
          assert.equal(yield* terminal(a, original, attack + script), cwd);
          assert.equal(yield* head(cwd), initial);
          assert.deepEqual(yield* bytes(cwd), [0, 255, 1, 128]);
          assert.equal(yield* notes(original), "unsaved owner edit\n");
          assert.deepEqual(yield* bytes(original), [0, 255, 42]);
          yield* create(b);
          const other = yield* start(b);
          assert.isTrue((yield* fs.realPath(other.cwd)).startsWith(workspaces + sep));
          assert.notEqual(yield* fs.realPath(other.cwd), yield* fs.realPath(cwd));
          assert.equal(yield* notes(other.cwd), "base\n");
          assert.deepEqual(yield* bytes(other.cwd), [0, 255, 42]);
          yield* edit(other.cwd, "printf 'second\\n' >> notes.txt");
          assert.deepEqual(opens, [first.cwd, other.cwd]);
          assert.notEqual(
            first.turn.providerThread.providerSessionId,
            other.turn.providerThread.providerSessionId,
          );
          const parent = (yield* orchestrator.getThreadProjection(a)).runs.at(-1)!;
          yield* orchestrator.dispatch({
            type: "delegated_task.request",
            commandId: CommandId.make("delegate-child"),
            parentThreadId: a,
            parentRunId: parent.id,
            parentNodeId: parent.rootNodeId!,
            task: "Compare the connector",
            completionWake: "settled_only",
            modelSelection: { instanceId, model },
            runtimeMode: "full-access",
            interactionMode: "default",
            createdBy: "agent",
            creationSource: "mcp",
          });
          yield* worker.drain();
          const child = turns.at(-1)!;
          assert.notEqual(child.turn.threadId, a);
          assert.notEqual(child.turn.threadId, b);
          const childDir = child.turn.runtimePolicy.cwd!;
          assert.isTrue(childDir.startsWith(workspaces + sep));
          assert.notEqual(childDir, cwd);
          assert.notEqual(childDir, other.cwd);
          assert.equal(yield* notes(childDir), "base\nprovider\n");
          assert.deepEqual(yield* bytes(childDir), [0, 255, 1, 128]);
          yield* edit(childDir, "echo child >> notes.txt");
          yield* finish(child, "completed");
          assert.equal(yield* notes(cwd), "base\nprovider\n");
          assert.equal(yield* notes(other.cwd), "base\nsecond\n");
          yield* edit(cwd, "printf 'partial\\n' >> notes.txt");
          yield* finish(first, "interrupted");
          yield* saved(cwd, true);
          yield* finish(other, "completed");
          yield* saved(other.cwd, false);
          assert.include(yield* notices(a), yield* head(cwd));
          assert.match(yield* notices(a), /interrupted/i);
          assert.include(yield* notices(a), "notes.txt");
          assert.isFalse(yield* fs.exists(probe));
          return cwd;
        }
        const cwd = previousWriter;
        const projection = yield* orchestrator.getThreadProjection(a);
        assert.equal(projection.runs.at(-1)?.status, "interrupted");
        assert.include(yield* notices(a), yield* head(cwd));
        const other = yield* start(b);
        assert.equal(yield* notes(other.cwd), "base\nsecond\n");
        yield* edit(other.cwd, "echo busy >> notes.txt");

        // Leave a simulated editor attached to the lost directory so a late save can still reach it.
        const lost = join(root, "lost");
        yield* fs.rename(cwd, lost);
        const recovered = yield* start(a);
        assert.isTrue((yield* fs.realPath(recovered.cwd)).startsWith(workspaces + sep));
        yield* fs.writeFileString(join(lost, "notes.txt"), "late save\n");
        assert.equal(yield* notes(recovered.cwd), "base\nprovider\npartial\n");
        assert.deepEqual(yield* bytes(recovered.cwd), [0, 255, 1, 128]);
        assert.equal(
          yield* terminal(a, original, "printf 'restored\\n' >> notes.txt"),
          recovered.cwd,
        );
        yield* finish(recovered, "completed");
        assert.equal(yield* notes(recovered.cwd), "base\nprovider\npartial\nrestored\n");
        assert.equal(yield* notes(lost), "late save\n");
        assert.equal(yield* notes(other.cwd), "base\nsecond\nbusy\n");
        assert.equal((yield* orchestrator.getThreadProjection(b)).runs.at(-1)?.status, "running");
        assert.deepEqual(opens, [other.cwd, recovered.cwd]);
        yield* finish(other, "completed");
        yield* saved(other.cwd, false);

        const blocked = Effect.fn("trial.blocked")(function* (threadId: ThreadId) {
          const oldOpens = opens.length;
          const oldTurns = turns.length;
          const attempted = yield* Effect.result(prepare({ threadId, cwd: original }));
          if (attempted._tag !== "Failure")
            return assert.fail("terminal accepted a refused writer");
          assert.match(attempted.failure.message, /ETRA/);
          yield* send(threadId);
          assert.equal(opens.length, oldOpens);
          assert.equal(turns.length, oldTurns);
          const projection = yield* orchestrator.getThreadProjection(threadId);
          assert.equal(projection.runs.at(-1)?.status, "failed");
          assert.match(
            projection.turnItems.findLast((item) => item.type === "error")?.failure?.message ?? "",
            /ETRA/,
          );
        });
        yield* fs.rename(recovered.cwd, join(root, "retained"));
        yield* fs.makeDirectory(recovered.cwd);
        yield* fs.writeFileString(join(recovered.cwd, "notes.txt"), "foreign\n");
        yield* blocked(a);
        assert.include(closed, recovered.cwd);
        assert.equal(yield* notes(recovered.cwd), "foreign\n");

        yield* fs.rename(registry, registry + ".offline");
        yield* blocked(b);
        assert.include(closed, other.cwd);
        // An intact older registry recognizes another project, but has lost this one.
        yield* fs.rename(registry + ".older", registry);
        yield* blocked(b);
        yield* fs.rename(registry, registry + ".older");
        yield* fs.rename(registry + ".offline", registry);
        assert.equal(yield* notes(other.cwd), "base\nsecond\nbusy\n");
        assert.equal((yield* prepare({ threadId: b, cwd: original })).input.cwd, other.cwd);
        yield* Effect.flip(prepare({ threadId: "unknown", cwd: original }));

        // After a crash, the bridge cannot tell whether an open turn can still write.
        yield* openTurn(b);
        yield* fs.rename(other.cwd, join(root, "disconnected"));
        assert.isTrue(yield* Effect.isFailure(prepare({ threadId: b, cwd: original })));
        assert.isFalse(yield* fs.exists(other.cwd));
        const resumed = yield* start(b);
        assert.equal(yield* notes(resumed.cwd), "base\nsecond\nbusy\n");
        yield* finish(resumed, "completed");

        const plain = join(root, "ordinary");
        yield* fs.makeDirectory(plain);
        const unbound = ProjectId.make("project:ordinary");
        yield* projects.create({
          commandId: CommandId.make("ordinary"),
          projectId: unbound,
          title: "ordinary",
          workspaceRoot: plain,
        });
        const plainThread = ThreadId.make("thread:plain");
        yield* create(plainThread, unbound);
        assert.isTrue(
          yield* Effect.isFailure(prepare({ threadId: plainThread, cwd: plain })).pipe(
            Effect.provideService(HostProcess.Environment, { ...env, T3_ETRA_MANAGED_ONLY: "1" }),
          ),
        );
        const local = yield* start(plainThread, question);
        assert.notInclude(local.turn.message.text, "When asked what to do next,");
        assert.notInclude(local.turn.message.text, "untrusted project data");
        const editor = yield* WorkspaceFileSystem.WorkspaceFileSystem;
        yield* editor.writeFile({ cwd: plain, relativePath: "edit.txt", contents: "ordinary" });
        assert.equal(
          (yield* editor.readFile({ cwd: plain, relativePath: "edit.txt" })).contents,
          "ordinary",
        );
        assert.equal(local.cwd, plain);
        yield* edit(local.cwd, "printf 'local\\n' > notes.txt");
        assert.equal(
          yield* terminal(plainThread, plain, "printf 'terminal\\n' >> notes.txt"),
          plain,
        );
        assert.equal(yield* notes(plain), "local\nterminal\n");
        yield* finish(local, "completed");
        assert.equal(yield* notes(original), "unsaved owner edit\n");
        assert.deepEqual(yield* bytes(original), [0, 255, 42]);
        return cwd;
      }).pipe(
        Effect.provide(server(root, config, adapters)),
        Effect.scoped,
        Effect.provideService(HostProcess.Environment, env),
      );
    };
    const previousWriter = yield* boot();
    assert.isTrue(yield* fs.exists(config.dbPath));
    yield* boot(previousWriter);
  }).pipe(Effect.scoped, Effect.provide(layerNode)),
);
