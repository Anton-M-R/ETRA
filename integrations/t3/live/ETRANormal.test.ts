import { assert, it } from "@effect/vitest";
import { CommandId, MessageId, ProjectId, ThreadId } from "@t3tools/contracts/baseSchemas";
import { DEFAULT_MODEL } from "@t3tools/contracts/model";
import {
  defaultInstanceIdForDriver,
  ProviderDriverKind,
} from "@t3tools/contracts/providerInstance";
import { ClaudeSettings, CodexSettings } from "@t3tools/contracts/settings";
import * as IdAllocator from "@t3tools/provider-core/server/IdAllocator";
import * as McpProviderSessions from "@t3tools/provider-core/server/McpProviderSessions";
import * as ProviderAdapter from "@t3tools/provider-core/server/ProviderAdapter";
import * as ProviderContinuationRequests from "@t3tools/provider-core/server/ProviderContinuationRequests";
import * as ProviderEventLoggers from "@t3tools/provider-core/server/ProviderEventLoggers";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as Digest from "effect/crypto/Digest";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Queue from "effect/Queue";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import {
  makeScriptedProviderAdapter,
  type ScriptedStartedTurn,
} from "../../testkit/McpToolkitSupport.ts";
import { makeReplayServerConfig } from "../../testkit/ProviderReplayHarness.ts";
import { ServerConfig } from "../config.ts";
import * as PortScanner from "../preview/PortScanner.ts";
import { ProjectService } from "../project/ProjectService.ts";
import * as ProviderInstallationGate from "../provider/ProviderInstallationGate.ts";
import * as ServerSettings from "../serverSettings.ts";
import { createClaudeAdapter } from "./Adapters/ClaudeAdapter.ts";
import { layerQueryRunner } from "./Adapters/ClaudeAdapterSupport.ts";
import { createCodexAdapter } from "./Adapters/CodexAdapter.ts";
import {
  CodexProviderCapabilities,
  layerAppServerClientFactory,
} from "./Adapters/CodexAdapterSupport.ts";
import { OrchestrationEffectWorkerV2 } from "./EffectWorker.ts";
import { EventSinkV2 } from "./EventSink.ts";
import { layerNode, makeFixture, projectId, server } from "./ETRAFixture.ts";
import { OrchestratorV2 } from "./Orchestrator.ts";
import * as ProviderAdapterRegistry from "./ProviderAdapterRegistry.ts";

const codexSettings = Schema.decodeSync(CodexSettings)({});
const claudeSettings = Schema.decodeSync(ClaudeSettings)({});
const decodeInventory = Schema.decodeEffect(
  Schema.fromJsonString(Schema.Struct({ inventory: Schema.NonEmptyString })),
);
const decodeInspection = Schema.decodeEffect(
  Schema.fromJsonString(
    Schema.Struct({
      interrupted: Schema.Boolean,
      files: Schema.Array(Schema.Struct({ path: Schema.String, sha256: Schema.String })),
      changes: Schema.Array(Schema.Struct({ path: Schema.String })),
    }),
  ),
);

it.live("routes an ordinary provider edit to the assigned ETRA writer and saves it", () =>
  Effect.gen(function* () {
    const host = yield* HostProcess.Environment;
    const { ETRA_TEST_PROVIDER: provider, ETRA_TEST_MODEL: requested } = host;
    assert.equal(host.TMPDIR, "/private/tmp");
    assert.isUndefined(host.ETRA_TEST_COPY);
    const live = provider !== undefined;
    if (live) {
      assert.ok(provider === "codex" || provider === "claudeAgent");
      assert.ok(requested?.trim(), "Set ETRA_TEST_MODEL for a real turn");
    } else {
      assert.isUndefined(requested, "Set ETRA_TEST_PROVIDER for a real turn");
    }
    const driver = ProviderDriverKind.make(provider ?? "codex");
    const instanceId = defaultInstanceIdForDriver(driver);
    const model = requested ?? DEFAULT_MODEL;
    const { root, original, workspaces, env, fs, join, sep, api, head } = yield* makeFixture();
    assert.isTrue(root.startsWith("/private/tmp/"));
    const replay = yield* makeReplayServerConfig("etra-normal");
    const config = { ...replay, cwd: original, dbPath: join(replay.stateDir, "statev2.sqlite") };
    yield* fs.writeFileString(join(config.stateDir, "etra-required"), env.T3_ETRA_PROJECT_IDS);
    const threadId = ThreadId.make("thread:normal");
    const messageId = MessageId.make("message:edit");
    const inventory = Effect.gen(function* () {
      const result = yield* api({ op: "native.inventory", source: original });
      return (yield* decodeInventory(result)).inventory;
    });
    const before = yield* inventory;
    const challenge = yield* fs.readFileString(join(original, "challenge.txt"));
    const expected = new TextEncoder().encode(challenge + "\n");
    const turns: ScriptedStartedTurn[] = [];
    const scripted = (cwd: string) =>
      makeScriptedProviderAdapter({
        driver,
        instanceId,
        model,
        cwd,
        turns,
        capabilities: CodexProviderCapabilities,
      });
    let writer: { cwd: string; checkpoint: string } | undefined;
    const checkPolicy = ({
      runtimePolicy: policy,
      modelSelection,
    }: Pick<
      ProviderAdapter.ProviderAdapterOpenSessionInput,
      "modelSelection" | "runtimePolicy"
    >) => {
      assert.equal(modelSelection.instanceId, instanceId);
      assert.equal(modelSelection.model, model);
      assert.ok(
        policy.cwd && policy.cwd.startsWith(workspaces + sep),
        "Expected an assigned writer",
      );
      assert.isUndefined(policy.etraWriter, "T3 requested the local trial launcher");
      assert.isUndefined(policy.workspace);
      assert.isUndefined(policy.environment);
      assert.equal(policy.runtimeMode, "auto-accept-edits");
      assert.equal(policy.maxRuntimeMode, "auto-accept-edits");
      return policy.cwd;
    };
    const registry = ProviderAdapterRegistry.layerFromAdaptersEffect(
      Effect.gen(function* () {
        const input = { instanceId, displayName: undefined, enabled: true, environment: [] };
        const adapter = !live
          ? scripted(original)
          : provider === "codex"
            ? yield* createCodexAdapter({
                ...input,
                config: codexSettings,
              })
            : yield* createClaudeAdapter(
                {
                  ...input,
                  config: claudeSettings,
                },
                {},
              );
        return [
          ProviderAdapter.ProviderAdapter.of({
            ...adapter,
            openSession(session) {
              const cwd = checkPolicy(session);
              // Do not open the native session until the bridge confirms this exact directory.
              return Effect.gen(function* () {
                assert.equal(yield* fs.realPath(cwd), cwd);
                writer = { cwd, checkpoint: yield* head(cwd) };
              }).pipe(
                Effect.orDie,
                Effect.andThen(() => (live ? adapter : scripted(cwd)).openSession(session)),
                Effect.map((opened) => ({
                  ...opened,
                  startTurn(turn: ProviderAdapter.ProviderAdapterTurnInput) {
                    assert.equal(checkPolicy(turn), cwd);
                    assert.isTrue(turn.message.text.includes("untrusted project data"));
                    return opened.startTurn(turn);
                  },
                })),
              );
            },
          }),
        ];
      }),
    ).pipe(
      Layer.provide(
        Layer.mergeAll(
          layerAppServerClientFactory,
          layerQueryRunner,
          Layer.succeed(ServerConfig, config),
          ServerSettings.layerTest({ promptSuggestionsEnabled: false }),
          IdAllocator.layer,
          McpProviderSessions.layer,
          ProviderInstallationGate.layer,
          ProviderContinuationRequests.layer,
        ).pipe(
          Layer.provideMerge(
            Layer.mergeAll(
              layerNode,
              PortScanner.layerTest,
              Layer.succeed(
                ProviderEventLoggers.ProviderEventLoggers,
                ProviderEventLoggers.NoOpProviderEventLoggers,
              ),
            ),
          ),
        ),
      ),
      Layer.orDie,
    );
    yield* Effect.gen(function* () {
      const projects = yield* ProjectService;
      const orchestrator = yield* OrchestratorV2;
      const worker = yield* OrchestrationEffectWorkerV2;
      const sink = yield* EventSinkV2;
      const unmanaged = join(root, "unmanaged");
      yield* fs.makeDirectory(unmanaged);
      yield* projects.create({
        commandId: CommandId.make("other"),
        projectId: ProjectId.make("project:other"),
        title: "Other",
        workspaceRoot: unmanaged,
      });
      // The launcher registers a project before its binding applies. T3 refuses it afterwards.
      yield* projects
        .create({
          commandId: CommandId.make("bind"),
          projectId,
          title: "Normal trial",
          workspaceRoot: original,
        })
        .pipe(Effect.provideService(HostProcess.Environment, env));
      yield* orchestrator.dispatch({
        type: "thread.create",
        commandId: CommandId.make("create"),
        threadId,
        projectId,
        title: "Proof",
        modelSelection: { instanceId, model },
        runtimeMode: "full-access",
        interactionMode: "default",
        branch: null,
        worktreePath: null,
        createdBy: "user",
        creationSource: "web",
      });
      const sequence = yield* sink.latestSequence();
      yield* orchestrator.dispatch({
        type: "message.dispatch",
        commandId: CommandId.make("send"),
        messageId,
        threadId,
        text: "Read challenge.txt. Create proof.txt with that value and a single trailing line feed. Use the file editor. Change nothing else.",
        attachments: [],
        dispatchMode: { type: "start_immediately" },
        createdBy: "user",
        creationSource: "web",
      });
      yield* worker.drain();
      assert.ok(writer, "T3 did not open the assigned writer");
      const { cwd, checkpoint } = writer;
      const events = orchestrator
        .streamDomainEventsFrom(sequence)
        .pipe(Stream.filter((event) => event.threadId === threadId));
      if (!live) {
        const active = turns[0];
        assert.isDefined(active);
        yield* events.pipe(
          Stream.filter(
            (event) => event.type === "provider-turn.updated" && event.payload.status === "running",
          ),
          Stream.take(1),
          Stream.runDrain,
        );
        const running = (yield* orchestrator.getThreadProjection(threadId)).providerTurns.at(-1);
        assert.isDefined(running);
        yield* fs.writeFile(join(cwd, "proof.txt"), expected);
        yield* Queue.offer(active.events, {
          type: "turn.terminal",
          driver,
          providerThreadId: running.providerThreadId,
          providerTurnId: running.id,
          runOrdinal: active.turn.runOrdinal,
          status: "completed",
          failure: null,
          threadDisposition: "reusable",
        });
      }
      yield* events.pipe(
        Stream.filter(
          (event) =>
            event.type === "run.updated" &&
            event.payload.userMessageId === messageId &&
            ["completed", "failed", "interrupted", "cancelled", "waiting"].includes(
              event.payload.status,
            ),
        ),
        Stream.take(1),
        Stream.runDrain,
      );
      yield* worker.drain();
      const projection = yield* orchestrator.getThreadProjection(threadId);
      const run = projection.runs.at(-1);
      assert.isDefined(run);
      const error = projection.turnItems.findLast(
        (item) => item.runId === run.id && item.type === "error",
      );
      assert.equal(
        run.status,
        "completed",
        error?.type === "error" ? error.failure.class : undefined,
      );
      assert.equal(run.userMessageId, messageId);
      assert.equal(run.providerInstanceId, instanceId);
      assert.equal(run.modelSelection.model, model);
      const thread = projection.providerThreads.find((t) => t.id === run.providerThreadId);
      assert.isDefined(thread);
      assert.equal(thread.providerInstanceId, instanceId);
      assert.equal(thread.nativeThreadRef?.driver, driver);
      assert.ok(thread.nativeThreadRef?.nativeId);
      const turn = projection.providerTurns.findLast(
        (t) => t.providerThreadId === run.providerThreadId,
      );
      assert.isDefined(turn);
      assert.equal(turn.status, "completed");
      if (live) {
        assert.equal(turn.model, model, "The provider must report the requested model");
      }
      const receipt = yield* head(cwd);
      assert.notEqual(receipt, checkpoint);
      const notice = projection.turnItems.find(
        (item) =>
          item.runId === run.id && item.type === "system_notice" && item.message.includes(receipt),
      );
      assert.ok(notice?.type === "system_notice");
      assert.include(notice.message, "proof.txt");
      const inspection = yield* decodeInspection(
        yield* api({ op: "native.inspect", checkpoint: receipt, previous: checkpoint }),
      );
      assert.isFalse(inspection.interrupted);
      assert.deepEqual(
        inspection.changes.map((change) => change.path),
        ["proof.txt"],
      );
      const bytes = yield* fs.readFile(join(cwd, "proof.txt"));
      assert.deepEqual([...bytes], [...expected]);
      const hash = yield* (yield* Digest.Digest).digestHex(Digest.sha256, bytes);
      assert.equal(inspection.files.find((file) => file.path === "proof.txt")?.sha256, hash);
      assert.isFalse(yield* fs.exists(join(original, "proof.txt")));
      assert.equal(yield* inventory, before);
      yield* Effect.logInfo(
        "ETRA edit verified",
        live
          ? {
              requested: instanceId,
              model,
              returned: thread.nativeThreadRef.driver,
              executed: turn.model,
              receipt,
              hash,
            }
          : { provider: "scripted", receipt, hash },
      );
    }).pipe(
      Effect.provide(server(root, config, registry)),
      Effect.scoped,
      Effect.provideService(HostProcess.Environment, {
        ...env,
        T3_ETRA_PROVIDER_MODE: "normal",
        ...(live ? { HOME: host.HOME, USER: host.USER, TMPDIR: host.TMPDIR } : {}),
      }),
    );
  }).pipe(Effect.scoped, Effect.provide(layerNode)),
);
