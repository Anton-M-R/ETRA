# Local model acceptance trial

Run this test on macOS with Python 3.11 or later and `/usr/bin/sandbox-exec`.
Put `codex` and `llama-server` on `PATH`. The tested versions are Codex 0.180.0
and llama-server 1.1.1 on Apple Silicon. Run one model trial at a time.

Use an existing Hugging Face cache at `~/.cache/huggingface/hub`. The default
file is `Qwen3.5-4B-Q4_K_M.gguf` from `unsloth/Qwen3.5-4B-GGUF`. The smaller
option is `Qwen3.5-0.8B-Q8_0.gguf` from `unsloth/Qwen3.5-0.8B-GGUF`. The
[runner](test_live.py) reads the cache blob that the snapshot points to.
It checks its SHA-256 against the [pinned models](local_model.py).
It downloads nothing and needs no account or API key.

## Run one isolated turn

From the ETRA root, run the first command for the default model. The second
command selects the smaller model.

```sh
python3 -IB integrations/t3/live/test_live.py
python3 -IB integrations/t3/live/test_live.py --model Qwen3.5-0.8B-Q8_0
```

The runner starts an offline server on a temporary loopback port. It checks
the loaded file and alias before it starts the [launcher](../isolation/etra-isolate).
Codex uses a disposable home and the local Responses endpoint. The launcher
applies the macOS sandbox. The turn uses `externalSandbox` because macOS can
reject a second sandbox with exit code 71.

The project contains only a proof file and a random challenge. Codex must
report no account, use the expected provider and model, and complete a shell
command in the writer. The test checks the command output, the changed bytes
and the final answer against the expected values. The last line reports the
number of tokens that the local server generated. The run fails if the count
is zero. A reply alone cannot pass the test.

## Run the patched T3 server test

Follow the [save and recovery trial](T3.md). After `--`, the runner executes
a trusted test command in the caller's directory. It sets `T3_ETRA_MODEL`,
`T3_ETRA_RESPONSES_PORT`, `ETRA_TEST_CODEX` and `ETRA_ROOT`. It selects the
service from `ETRAD_BIN`, then `$ETRA_ROOT/etrad`, then the checkout build
at `service/target/debug/etrad`. The command gets a temporary home. The
command itself runs outside the provider sandbox. Use a disposable checkout.

Both tests default to 180 seconds and cap each model response at 256 tokens.
For a large test copy, put `--timeout 1200` before `--` to allow 20 minutes.
On exit or interruption the runner stops its process groups and removes the
temporary files. It starts no proxy. For the two pinned models the shared
[server helper](local_model.py) adjusts a temporary copy of the chat template
to retain later system messages. It leaves the cached model unchanged.
