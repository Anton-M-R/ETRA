import * as NodeCrypto from "@effect/platform-node/NodeCrypto";
import * as NodeServices from "@effect/platform-node/NodeServices";
import { assert, it } from "@effect/vitest";
import { CommandId, MessageId, ProjectId, ThreadId } from "@t3tools/contracts/baseSchemas";
import { ProviderDriverKind, ProviderInstanceId } from "@t3tools/contracts/providerInstance";
import * as McpProviderSessions from "@t3tools/provider-core/server/McpProviderSessions";
import * as ProviderContinuationRequests from "@t3tools/provider-core/server/ProviderContinuationRequests";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as PtyAdapter from "@t3tools/shared/PtyAdapter";
import * as Deferred from "effect/Deferred";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as FetchHttpClient from "effect/http/FetchHttpClient";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";
import * as Layer from "effect/Layer";
import * as Queue from "effect/Queue";
import * as Stream from "effect/Stream";
import * as McpToolkitSupport from "../../testkit/McpToolkitSupport.ts";
import * as ProviderReplayHarness from "../../testkit/ProviderReplayHarness.ts";
import * as CheckpointStore from "../checkpointing/CheckpointStore.ts";
import * as ServerConfig from "../config.ts";
import * as GitWorkflow from "../git/GitWorkflowService.ts";
import * as McpSessionRegistryTestkit from "../mcp/McpSessionRegistry.testkit.ts";
import * as SqlitePersistence from "../persistence/Sqlite.ts";
import * as ManagedPolicy from "../policy/ManagedPolicy.ts";
import * as ProcessRunner from "../processRunner.ts";
import * as ProjectEnrichmentService from "../project/ProjectEnrichmentService.ts";
import * as ProjectFaviconResolver from "../project/ProjectFaviconResolver.ts";
import * as ProjectService from "../project/ProjectService.ts";
import * as ProjectSetupScriptRunner from "../project/ProjectSetupScriptRunner.ts";
import * as RepositoryIdentityResolver from "../project/RepositoryIdentityResolver.ts";
import * as T3ProjectFileLoader from "../project/T3ProjectFileLoader.ts";
import * as WorktreeSetupTracker from "../project/WorktreeSetupTracker.ts";
import * as ProviderInstallationGate from "../provider/ProviderInstallationGate.ts";
import * as ProviderInstanceRegistry from "../provider/ProviderInstanceRegistry.ts";
import * as ServerSettings from "../serverSettings.ts";
import * as AgentSourceControlEnvironment from "../sourceControl/AgentSourceControlEnvironment.ts";
import * as ServerSourceControlHost from "../sourceControl/ServerSourceControlHost.ts";
import * as SourceControlProviderRegistry from "../sourceControl/SourceControlProviderRegistry.ts";
import * as TerminalManager from "../terminal/Manager.ts";
import * as NodePtyAdapter from "../terminal/NodePtyAdapter.ts";
import * as TextGeneration from "../textGeneration/TextGeneration.ts";
import * as GitVcsDriver from "../vcs/GitVcsDriver.ts";
import * as VcsDriverRegistry from "../vcs/VcsDriverRegistry.ts";
import * as VcsProcess from "../vcs/VcsProcess.ts";
import * as LayoutCommandApprovals from "../workspace/LayoutCommandApprovals.ts";
import * as TaskFolders from "../workspace/TaskFolders.ts";
import * as TaskFolderStore from "../workspace/TaskFolderStore.ts";
import * as WorkspaceFolders from "../workspace/WorkspaceFolders.ts";
import * as WorkspacePaths from "../workspace/WorkspacePaths.ts";
import * as Restore from "../workspace/restoreMissingWorktree.ts";
import { CodexProviderCapabilities } from "./Adapters/CodexAdapterSupport.ts";
import * as CommandOutputHub from "./CommandOutputHub.ts";
import * as EffectWorker from "./EffectWorker.ts";
import * as EventSink from "./EventSink.ts";
import * as Orchestrator from "./Orchestrator.ts";
import * as ProjectStore from "./ProjectStore.ts";
import * as ProjectionStore from "./ProjectionStore.ts";
import * as ProviderAdapterRegistry from "./ProviderAdapterRegistry.ts";
import * as RuntimeLayer from "./runtimeLayer.ts";
import * as RuntimePolicy from "./RuntimePolicy.ts";
import * as ThreadCommandExecutor from "./ThreadCommandExecutor.ts";
import * as ThreadManagement from "./ThreadManagementService.ts";

const instanceId = ProviderInstanceId.make("codex");
const driver = ProviderDriverKind.make("codex");
const model = "test-model";
const projectId = ProjectId.make("project:etra");
const layerNode = Layer.merge(NodeServices.layer, NodeCrypto.layer);

// The standard replay harness replaces the runtime policy. Keep the real project lookup here.
function server(
  root: string,
  registry: Layer.Layer<ProviderAdapterRegistry.ProviderAdapterRegistryV2>,
) {
  const terminal = Layer.effect(
    TerminalManager.TerminalManager,
    Effect.gen(function* () {
      return yield* TerminalManager.makeWithOptions({
        logsDir: (yield* Path.Path).join(root, "logs"),
        ptyAdapter: yield* PtyAdapter.PtyAdapter,
        env: { HOME: root, PATH: "/usr/bin:/bin", SHELL: "/bin/sh", PS1: "T3-READY " },
      });
    }),
  );
  return Layer.mergeAll(RuntimeLayer.layerCore, ThreadCommandExecutor.layer).pipe(
    Layer.provideMerge(
      Layer.mergeAll(
        Restore.layerThreadWorktreeRestore,
        ProjectSetupScriptRunner.layer,
        RuntimePolicy.layerFromProjectStore,
        TextGeneration.layer,
        CommandOutputHub.layer,
      ),
    ),
    Layer.provideMerge(
      Layer.mergeAll(
        registry,
        AgentSourceControlEnvironment.layer,
        McpProviderSessions.layer,
        McpSessionRegistryTestkit.layer,
        ProviderContinuationRequests.layer,
        RuntimeLayer.layerEventSink,
        RuntimeLayer.layerProjectService,
        TaskFolders.layer,
        WorkspaceFolders.layer,
        CheckpointStore.layer,
        ProviderInstallationGate.layer,
        Layer.effect(
          SourceControlProviderRegistry.SourceControlProviderRegistry,
          SourceControlProviderRegistry.makeWithProviders([]),
        ),
      ),
    ),
    Layer.provideMerge(
      Layer.mergeAll(
        ProjectionStore.layer,
        ProjectStore.layer,
        TaskFolderStore.layer,
        LayoutCommandApprovals.layer,
        WorktreeSetupTracker.layer,
        ProjectEnrichmentService.layer,
        GitWorkflow.layerGitOnly,
        ServerSourceControlHost.layer,
        terminal,
      ),
    ),
    Layer.provideMerge(
      Layer.mergeAll(
        ProjectFaviconResolver.layer,
        RepositoryIdentityResolver.layer,
        GitVcsDriver.layer,
        VcsDriverRegistry.layer,
        NodePtyAdapter.layer,
        ProcessRunner.layer,
      ),
    ),
    Layer.provideMerge(
      Layer.mergeAll(
        WorkspacePaths.layer,
        T3ProjectFileLoader.layer,
        ProviderInstanceRegistry.layerEmpty,
        ServerSettings.layerTest({ promptSuggestionsEnabled: false }),
        ManagedPolicy.layerTest(),
        Layer.effect(
          ServerConfig.ServerConfig,
          ProviderReplayHarness.makeReplayServerConfig("etra"),
        ),
        VcsProcess.layer,
        FetchHttpClient.layer,
        SqlitePersistence.layerMemory,
      ),
    ),
    Layer.provideMerge(layerNode),
  );
}

const fixture = Effect.gen(function* () {
  const fs = yield* FileSystem.FileSystem;
  const { join, sep } = yield* Path.Path;
  const host = yield* HostProcess.Environment;
  const root = yield* fs.realPath(yield* fs.makeTempDirectoryScoped({ prefix: "etra-t3-" }));
  const original = join(root, "original");
  const registry = join(root, "owner", "registry.sqlite");
  const store = join(root, "store");
  const workspaces = join(root, "writers");
  const repo = host.ETRA_ROOT;
  assert.isDefined(repo, "Set ETRA_ROOT to the ETRA checkout");
  const etrad = yield* fs.realPath(join(repo, "service/target/debug/etrad"));
  const bridge = yield* fs.realPath(join(repo, "integrations/t3/bridge/etra-t3"));
  const env = {
    PATH: host.PATH,
    HOME: root,
    T3_ETRA_BRIDGE: bridge,
    T3_ETRA_REGISTRY: registry,
    T3_ETRA_PROJECT_IDS: JSON.stringify([projectId]),
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_CONFIG_GLOBAL: "/dev/null",
  };
  const runner = yield* ProcessRunner.make();
  const exec = Effect.fn("trial.exec")(function* (
    command: string,
    args: string[],
    stdin?: string,
    cwd = root,
  ) {
    const reply = yield* runner.run({ command, args, stdin, env, cwd });
    assert.equal(Number(reply.code), 0, reply.stderr);
    return reply.stdout;
  });
  const api = (body: object) => exec(etrad, ["api", store], JSON.stringify(body));
  yield* fs.makeDirectory(join(root, "owner"));
  yield* fs.makeDirectory(original);
  yield* fs.writeFileString(join(original, "notes.txt"), "base\n");
  yield* fs.writeFileString(join(original, ".gitignore"), "part.bin\n");
  yield* fs.writeFile(join(original, "part.bin"), Uint8Array.of(0, 255, 42));
  yield* exec("git", ["init", "-q", original]);
  yield* exec("git", ["-C", original, "check-ignore", "-q", "part.bin"]);
  yield* exec(etrad, ["create", store]);
  const adopted = yield* api({
    op: "native.adopt",
    source: original,
    include: ["."],
    proposal: "owner",
    destination: join(root, "seed"),
    request_id: "adopt",
  });
  const receipt = Schema.Struct({ checkpoint: Schema.NonEmptyString });
  const { checkpoint } = yield* Schema.decodeEffect(Schema.fromJsonString(receipt))(adopted);
  const bind = (id: string) =>
    exec(bridge, [
      "bind",
      "--project-id",
      id,
      "--store",
      store,
      "--checkpoint",
      checkpoint,
      "--workspaces",
      workspaces,
      "--etrad",
      etrad,
    ]);
  yield* bind("project:older");
  yield* fs.rename(registry, registry + ".older");
  yield* bind(projectId);
  yield* fs.writeFileString(join(original, "notes.txt"), "unsaved owner edit\n");
  const head = Effect.fn("trial.head")(function* (
    dir: string,
    op: "native.list" | "native.sync" = "native.list",
  ) {
    const list = Schema.Struct({
      workspaces: Schema.Array(Schema.Struct({ ...receipt.fields, destination: Schema.String })),
    });
    const { workspaces: copies } = yield* Schema.decodeEffect(Schema.fromJsonString(list))(
      yield* api({ op }),
    );
    const copy = copies.find((item) => item.destination === dir);
    assert.isDefined(copy);
    return copy.checkpoint;
  });
  const saved = Effect.fn("trial.saved")(function* (dir: string, interrupted: boolean) {
    const current = yield* head(dir);
    assert.notEqual(current, checkpoint);
    const capture = Schema.Struct({ interrupted: Schema.Boolean });
    const status = yield* Schema.decodeEffect(Schema.fromJsonString(capture))(
      yield* api({ op: "native.inspect", checkpoint: current }),
    );
    assert.equal(status.interrupted, interrupted);
  });
  const openTurn = (thread_id: ThreadId) =>
    exec(bridge, [], JSON.stringify({ op: "prepare", project_id: projectId, thread_id }));
  const edit = (cwd: string, script: string) => exec("/bin/sh", ["-c", script], undefined, cwd);
  return { root, original, env, workspaces, registry, head, saved, openTurn, edit, fs, join, sep };
});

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
    const turns: McpToolkitSupport.ScriptedStartedTurn[] = [];
    const opens: Array<string | null> = [];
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
        return adapter(cwd).openSession(session);
      },
    });
    yield* Effect.gen(function* () {
      const projects = yield* ProjectService.ProjectService;
      const orchestrator = yield* Orchestrator.OrchestratorV2;
      const worker = yield* EffectWorker.OrchestrationEffectWorkerV2;
      const sink = yield* EventSink.EventSinkV2;
      const threads = yield* ThreadManagement.ThreadManagementService;
      const prepare = yield* Restore.makePrepareTerminalLaunch(threads.getThreadShell);
      const manager = yield* TerminalManager.TerminalManager;
      const a = ThreadId.make("thread:a");
      let seq = 0;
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
      const send = Effect.fn("trial.send")(function* (threadId: ThreadId) {
        seq++;
        yield* orchestrator.dispatch({
          type: "message.dispatch",
          commandId: CommandId.make("send:" + seq),
          messageId: MessageId.make("message:" + seq),
          threadId,
          text: "Edit notes",
          attachments: [],
          dispatchMode: { type: "start_immediately" },
          createdBy: "user",
          creationSource: "web",
        });
        yield* worker.drain();
      });
      const start = Effect.fn("trial.start")(function* (threadId: ThreadId) {
        const previous = turns.length;
        const before = yield* sink.latestSequence();
        yield* send(threadId);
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
      yield* projects.create({
        commandId: CommandId.make("bind"),
        projectId,
        title: "trial",
        workspaceRoot: original,
      });
      yield* create(a);
      const first = yield* start(a);
      const cwd = first.cwd;
      assert.isTrue((yield* fs.realPath(cwd)).startsWith(workspaces + sep));
      assert.equal(opens[0], cwd);
      const notes = (dir: string) => fs.readFileString(join(dir, "notes.txt"));
      const bytes = (dir: string) =>
        fs.readFile(join(dir, "part.bin")).pipe(Effect.map((chunk) => Array.from(chunk)));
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
      const b = ThreadId.make("thread:b");
      yield* create(b);
      const other = yield* start(b);
      assert.isTrue((yield* fs.realPath(other.cwd)).startsWith(workspaces + sep));
      assert.notEqual(yield* fs.realPath(other.cwd), yield* fs.realPath(cwd));
      assert.equal(yield* notes(other.cwd), "base\n");
      assert.deepEqual(yield* bytes(other.cwd), [0, 255, 42]);
      yield* edit(other.cwd, "printf 'second\\n' >> notes.txt");
      yield* finish(first, "interrupted");
      yield* saved(cwd, true);

      // Leave a simulated editor attached to the lost directory so a late save can still reach it.
      const lost = join(root, "lost");
      yield* fs.rename(cwd, lost);
      const recovered = yield* start(a);
      assert.isTrue((yield* fs.realPath(recovered.cwd)).startsWith(workspaces + sep));
      yield* fs.writeFileString(join(lost, "notes.txt"), "late save\n");
      assert.equal(yield* notes(recovered.cwd), "base\nprovider\n");
      assert.deepEqual(yield* bytes(recovered.cwd), [0, 255, 1, 128]);
      assert.equal(
        yield* terminal(a, original, "printf 'restored\\n' >> notes.txt"),
        recovered.cwd,
      );
      yield* finish(recovered, "completed");
      assert.equal(yield* notes(recovered.cwd), "base\nprovider\nrestored\n");
      assert.equal(yield* notes(lost), "late save\n");
      assert.equal(yield* notes(other.cwd), "base\nsecond\n");
      assert.equal((yield* orchestrator.getThreadProjection(b)).runs.at(-1)?.status, "running");
      assert.lengthOf(opens, 1);
      yield* finish(other, "completed");
      yield* saved(other.cwd, false);

      const blocked = Effect.fn("trial.blocked")(function* (threadId: ThreadId) {
        const oldOpens = opens.length;
        const oldTurns = turns.length;
        const attempted = yield* Effect.result(prepare({ threadId, cwd: original }));
        if (attempted._tag !== "Failure") return assert.fail("terminal accepted a refused writer");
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
      assert.equal(yield* notes(recovered.cwd), "foreign\n");

      yield* fs.rename(registry, registry + ".offline");
      yield* blocked(b);
      // An intact older registry recognizes another project, but has lost this one.
      yield* fs.rename(registry + ".older", registry);
      yield* blocked(b);
      yield* fs.rename(registry, registry + ".older");
      yield* fs.rename(registry + ".offline", registry);
      assert.equal(yield* notes(other.cwd), "base\nsecond\n");
      assert.equal((yield* prepare({ threadId: b, cwd: original })).input.cwd, other.cwd);
      yield* Effect.flip(prepare({ threadId: "unknown", cwd: original }));

      // After a crash, the bridge cannot tell whether an open turn can still write.
      yield* openTurn(b);
      yield* fs.rename(other.cwd, join(root, "disconnected"));
      assert.isTrue(yield* Effect.isFailure(prepare({ threadId: b, cwd: original })));
      assert.isFalse(yield* fs.exists(other.cwd));
      const resumed = yield* start(b);
      assert.equal(yield* notes(resumed.cwd), "base\nsecond\n");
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
      const local = yield* start(plainThread);
      assert.equal(local.cwd, plain);
      yield* edit(local.cwd, "printf 'local\\n' > notes.txt");
      assert.equal(yield* terminal(plainThread, plain, "printf 'terminal\\n' >> notes.txt"), plain);
      assert.equal(yield* notes(plain), "local\nterminal\n");
      yield* finish(local, "completed");
      assert.equal(yield* notes(original), "unsaved owner edit\n");
      assert.deepEqual(yield* bytes(original), [0, 255, 42]);
      assert.isFalse(yield* fs.exists(probe), "PTY wrote outside the assigned writer directory");
    }).pipe(
      Effect.provide(server(root, adapters)),
      Effect.provideService(HostProcess.Environment, env),
    );
  }).pipe(Effect.scoped, Effect.provide(layerNode)),
);
