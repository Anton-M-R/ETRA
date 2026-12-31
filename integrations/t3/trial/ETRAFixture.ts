import * as NodeCrypto from "@effect/platform-node/NodeCrypto";
import * as NodeServices from "@effect/platform-node/NodeServices";
import { assert } from "@effect/vitest";
import { ProjectId, ThreadId } from "@t3tools/contracts/baseSchemas";
import { ProviderInstanceId } from "@t3tools/contracts/providerInstance";
import * as McpProviderSessions from "@t3tools/provider-core/server/McpProviderSessions";
import * as ProviderContinuationRequests from "@t3tools/provider-core/server/ProviderContinuationRequests";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as PtyAdapter from "@t3tools/shared/PtyAdapter";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as FetchHttpClient from "effect/http/FetchHttpClient";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";
import * as Layer from "effect/Layer";
import * as CheckpointStore from "../checkpointing/CheckpointStore.ts";
import * as ServerConfig from "../config.ts";
import * as GitWorkflow from "../git/GitWorkflowService.ts";
import * as McpSessionRegistryTestkit from "../mcp/McpSessionRegistry.testkit.ts";
import * as SqlitePersistence from "../persistence/Sqlite.ts";
import * as ManagedPolicy from "../policy/ManagedPolicy.ts";
import * as ProcessRunner from "../processRunner.ts";
import * as ProjectEnrichmentService from "../project/ProjectEnrichmentService.ts";
import * as ProjectFaviconResolver from "../project/ProjectFaviconResolver.ts";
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
import * as KnownWorkspaces from "../workspace/KnownWorkspaces.ts";
import * as WorkspaceFileSystem from "../workspace/WorkspaceFileSystem.ts";
import * as WorkspaceEntries from "../workspace/WorkspaceEntries.ts";
import * as WorkspacePaths from "../workspace/WorkspacePaths.ts";
import * as Restore from "../workspace/restoreMissingWorktree.ts";
import * as CommandOutputHub from "./CommandOutputHub.ts";
import * as ProjectStore from "./ProjectStore.ts";
import * as ProjectionStore from "./ProjectionStore.ts";
import * as ProviderAdapterRegistry from "./ProviderAdapterRegistry.ts";
import * as RuntimeLayer from "./runtimeLayer.ts";
import * as RuntimePolicy from "./RuntimePolicy.ts";
import * as ThreadCommandExecutor from "./ThreadCommandExecutor.ts";
import * as SecureRandom from "effect/crypto/SecureRandom";

export const instanceId = ProviderInstanceId.make("codex");
export const projectId = ProjectId.make("project:etra");
const projectList = JSON.stringify([projectId]);
export const layerNode = Layer.merge(NodeServices.layer, NodeCrypto.layer);

// The standard replay harness replaces the runtime policy. Keep the real project lookup here.
export function server(
  root: string,
  config: ServerConfig.ServerConfig["Service"],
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
  return Layer.mergeAll(
    RuntimeLayer.layerCore,
    ThreadCommandExecutor.layer,
    WorkspaceFileSystem.layer,
  ).pipe(
    Layer.provideMerge(Layer.mergeAll(KnownWorkspaces.layer, WorkspaceEntries.layer)),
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
        Layer.succeed(ServerConfig.ServerConfig, config),
        VcsProcess.layer,
        FetchHttpClient.layer,
        SqlitePersistence.layerFromPath(config.dbPath),
      ),
    ),
    Layer.provideMerge(layerNode),
  );
}

export const makeFixture = Effect.fn("trial.makeFixture")(function* (projectCopy?: string) {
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
  const etrad = yield* fs.realPath(
    host.ETRAD_BIN ??
      ((yield* fs.exists(join(repo, "etrad")))
        ? join(repo, "etrad")
        : join(repo, "service/target/debug/etrad")),
  );
  const bridge = yield* fs.realPath(join(repo, "integrations/t3/bridge/etra-t3"));
  const env = {
    PATH: host.PATH,
    HOME: root,
    T3_ETRA_ISOLATE: join(repo, "integrations/t3/isolation/etra-isolate"),
    T3_ETRA_BRIDGE: bridge,
    T3_ETRA_REGISTRY: registry,
    T3_ETRA_PROJECT_IDS: projectList,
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
    const reply = yield* runner.run({
      command,
      args,
      stdin,
      env,
      cwd,
      ...(projectCopy ? { timeout: "5 minutes", maxOutputBytes: 128 * 1024 * 1024 } : {}),
    });
    assert.equal(Number(reply.code), 0, reply.stderr);
    return reply.stdout;
  });
  const api = (body: object) => exec(etrad, ["api", store], JSON.stringify(body));
  yield* fs.makeDirectory(join(root, "owner"));
  yield* fs.makeDirectory(original);
  if (projectCopy) yield* fs.copy(projectCopy, join(original, "project-copy"));
  const challenge = (yield* (yield* SecureRandom.SecureRandom).uuidV4()).slice(0, 8);
  yield* fs.writeFileString(join(original, "challenge.txt"), challenge);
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
  return {
    api,
    checkpoint,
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
  };
});

export const fixture = makeFixture();
