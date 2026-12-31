import { assert, it } from "@effect/vitest";
import { CommandId, MessageId, ThreadId } from "@t3tools/contracts/baseSchemas";
import { CodexSettings } from "@t3tools/contracts/settings";
import * as IdAllocator from "@t3tools/provider-core/server/IdAllocator";
import * as McpProviderSessions from "@t3tools/provider-core/server/McpProviderSessions";
import * as ProviderAdapter from "@t3tools/provider-core/server/ProviderAdapter";
import * as ProviderContinuationRequests from "@t3tools/provider-core/server/ProviderContinuationRequests";
import * as ProviderEventLoggers from "@t3tools/provider-core/server/ProviderEventLoggers";
import * as HostProcess from "@t3tools/shared/HostProcess";
import * as Digest from "effect/crypto/Digest";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Layer from "effect/Layer";
import * as Schema from "effect/Schema";
import * as Stream from "effect/Stream";
import { makeReplayServerConfig } from "../../testkit/ProviderReplayHarness.ts";
import { ServerConfig } from "../config.ts";
import * as PortScanner from "../preview/PortScanner.ts";
import { ProjectService } from "../project/ProjectService.ts";
import * as ServerSettings from "../serverSettings.ts";
import { createCodexAdapter } from "./Adapters/CodexAdapter.ts";
import { layerAppServerClientFactory } from "./Adapters/CodexAdapterSupport.ts";
import { OrchestrationEffectWorkerV2 } from "./EffectWorker.ts";
import { EventSinkV2 } from "./EventSink.ts";
import { instanceId, layerNode, makeFixture, projectId, server } from "./ETRAFixture.ts";
import { OrchestratorV2 } from "./Orchestrator.ts";
import * as ProviderAdapterRegistry from "./ProviderAdapterRegistry.ts";

const decodeSettings = Schema.decodeEffect(CodexSettings);
const decodeInspection = Schema.decodeEffect(
  Schema.fromJsonString(
    Schema.Struct({
      interrupted: Schema.Boolean,
      files: Schema.Array(Schema.Struct({ path: Schema.String, sha256: Schema.String })),
      changes: Schema.Array(Schema.Struct({ path: Schema.String })),
    }),
  ),
);

it.live("saves a live Codex edit and resumes the same conversation after losing the writer", () =>
  Effect.gen(function* () {
    const host = yield* HostProcess.Environment;
    const {
      ETRA_TEST_CODEX: binaryPath,
      T3_ETRA_MODEL: model,
      T3_ETRA_RESPONSES_PORT: port,
    } = host;
    assert.ok(binaryPath?.startsWith("/") && model && port, "Run this test through test_live.py");
    const projectCopy = host.ETRA_TEST_COPY;
    if (projectCopy !== undefined) {
      const files = yield* FileSystem.FileSystem;
      assert.isTrue(projectCopy.startsWith("/") && projectCopy !== "/");
      assert.equal(yield* files.realPath(projectCopy), projectCopy);
      assert.equal((yield* files.lstat(projectCopy)).type, "Directory");
    }
    const { root, original, workspaces, env, fs, join, sep, api, checkpoint, head } =
      yield* makeFixture(projectCopy);
    const config = {
      ...(yield* makeReplayServerConfig("etra-live")),
      dbPath: join(root, "statev2.sqlite"),
    };
    const settings = yield* decodeSettings({
      binaryPath,
      homePath: host.CODEX_HOME,
    });
    const threadId = ThreadId.make("thread:live");
    const challenge = yield* fs.readFileString(join(original, "challenge.txt"));
    const proof = (cwd: string) => fs.readFileString(join(cwd, "proof.txt"));
    const inventory = Effect.gen(function* () {
      const schema = Schema.fromJsonString(Schema.Struct({ inventory: Schema.NonEmptyString }));
      const result = yield* api({ op: "native.inventory", source: original });
      return (yield* Schema.decodeEffect(schema)(result)).inventory;
    });
    const sourceBefore = yield* inventory;

    const boot = (previous?: { cwd: string; receipt: string; nativeId: string }) => {
      let writer: string | undefined;
      const registry = ProviderAdapterRegistry.layerFromAdaptersEffect(
        Effect.gen(function* () {
          const adapter = yield* createCodexAdapter({
            instanceId,
            displayName: undefined,
            enabled: true,
            environment: [],
            config: settings,
          });
          return [
            ProviderAdapter.ProviderAdapter.of({
              ...adapter,
              openSession(input) {
                // Refuse to start even a test CLI if T3 has lost the managed binding.
                const { cwd, etraWriter } = input.runtimePolicy;
                assert.equal(etraWriter?.launcher, env.T3_ETRA_ISOLATE);
                assert.ok(cwd && cwd.startsWith(workspaces + sep));
                writer = cwd;
                return adapter.openSession(input).pipe(
                  Effect.map((session) => ({
                    ...session,
                    startTurn(turn: ProviderAdapter.ProviderAdapterTurnInput) {
                      assert.isTrue(turn.message.text.includes("untrusted project data"));
                      return session.startTurn(turn);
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
            Layer.succeed(ServerConfig, config),
            ServerSettings.layerTest({ promptSuggestionsEnabled: false }),
            IdAllocator.layer,
            McpProviderSessions.layer,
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
      return Effect.gen(function* () {
        const projects = yield* ProjectService;
        const orchestrator = yield* OrchestratorV2;
        const worker = yield* OrchestrationEffectWorkerV2;
        const sink = yield* EventSinkV2;
        if (previous === undefined) {
          yield* projects.create({
            commandId: CommandId.make("bind"),
            projectId,
            title: "Live trial",
            workspaceRoot: original,
          });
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
        } else {
          const prior = yield* orchestrator.getThreadProjection(threadId);
          assert.equal(prior.runs.at(-1)?.status, "completed");
          assert.isTrue(
            prior.turnItems.some(
              (item) => item.type === "system_notice" && item.message.includes(previous.receipt),
            ),
          );
          assert.isFalse(yield* fs.exists(previous.cwd));
        }

        const send = Effect.fn("trial.live.send")(function* (turn: string, text: string) {
          const before = yield* sink.latestSequence();
          const messageId = MessageId.make("message:" + turn);
          yield* orchestrator.dispatch({
            type: "message.dispatch",
            commandId: CommandId.make("send:" + turn),
            messageId,
            threadId,
            text,
            attachments: [],
            dispatchMode: { type: "start_immediately" },
            createdBy: "user",
            creationSource: "web",
          });
          yield* worker.drain();
          const started = (yield* orchestrator.getThreadProjection(threadId)).runs.at(-1);
          assert.equal(started?.userMessageId, messageId);
          assert.notEqual(started?.status, "starting", "Provider did not start");
          yield* orchestrator.streamDomainEventsFrom(before).pipe(
            Stream.filter(
              (event) =>
                event.threadId === threadId &&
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
          assert.equal(run.userMessageId, messageId);
          const items = projection.turnItems.filter((item) => item.runId === run.id);
          assert.equal(run.status, "completed", turn);
          const nativeId = projection.providerThreads.find((t) => t.id === run.providerThreadId)
            ?.nativeThreadRef?.nativeId;
          assert.ok(nativeId);
          return { items, nativeId };
        });

        if (projectCopy && !previous) {
          const question = yield* send(
            "question",
            "What should we work on next, and why? Use only the context you already have. Answer in two sentences.",
          );
          const reply = question.items.findLast((item) => item.type === "assistant_message");
          assert.ok(reply && reply.text.trim());
          assert.isFalse(question.items.some((item) => item.type === "command_execution"));
          yield* Effect.logInfo("Local project recommendation", reply.text);
        }
        const turn = previous ? "resume" : "first";
        const command = previous
          ? "echo tango >> proof.txt && cat proof.txt"
          : "echo foxtrot > proof.txt && cat challenge.txt";
        const { items, nativeId } = yield* send(
          turn,
          "Use the shell tool to run exactly this command once: " +
            command +
            "\nReply with only the output of the command.",
        );
        const cwd = writer;
        assert.ok(cwd);
        if (previous) {
          assert.equal(cwd, previous.cwd);
          assert.equal(nativeId, previous.nativeId);
        }
        const expected = previous ? "foxtrot\ntango\n" : "foxtrot\n";
        const shell = items.filter((item) => item.type === "command_execution");
        assert.lengthOf(shell, 1);
        assert.equal(shell[0]!.exitCode, 0);
        assert.equal(shell[0]!.output?.trim(), (previous ? expected : challenge).trim());
        assert.equal(yield* proof(cwd), expected);
        const receipt = yield* head(cwd);
        const prior = previous?.receipt ?? checkpoint;
        assert.notEqual(receipt, prior);
        const inspection = yield* decodeInspection(
          yield* api({ op: "native.inspect", checkpoint: receipt, previous: prior }),
        );
        assert.isFalse(inspection.interrupted);
        assert.deepEqual(
          inspection.changes.map((change) => change.path),
          ["proof.txt"],
        );
        const hash = yield* (yield* Digest.Digest).digestHex(
          Digest.sha256,
          new TextEncoder().encode(expected),
        );
        assert.equal(inspection.files.find((file) => file.path === "proof.txt")?.sha256, hash);
        if (projectCopy)
          assert.isTrue(
            inspection.files.some((file) => file.path.startsWith("project-copy/")),
            "No files retained from the supplied copy",
          );
        const notice = items.find(
          (item) => item.type === "system_notice" && item.message.includes(receipt),
        );
        assert.ok(notice?.type === "system_notice");
        assert.include(notice.message, "proof.txt");
        assert.isFalse(yield* fs.exists(join(original, "proof.txt")));
        assert.equal(yield* inventory, sourceBefore);
        return { cwd, receipt, nativeId };
      }).pipe(
        Effect.provide(server(root, config, registry)),
        Effect.scoped,
        Effect.provideService(HostProcess.Environment, { ...env, T3_ETRA_RESPONSES_PORT: port }),
      );
    };
    const first = yield* boot();
    assert.isTrue(yield* fs.exists(config.dbPath));
    const lost = join(root, "disconnected");
    yield* fs.rename(first.cwd, lost);
    yield* boot(first);
    assert.equal(yield* proof(lost), "foxtrot\n");
  }).pipe(Effect.scoped, Effect.provide(layerNode)),
);
